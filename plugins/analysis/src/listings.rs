//! A single consumer owns the tree and its counters. Providers that support
//! independent checked reads may overlap directory round trips on one mount.
use super::{Location, Pending, Report, Scan, ScanMethod};
use itinavis_files::{Entry, FileSource, TreeListing};
use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread,
    time::Duration,
};

#[cfg(test)]
mod tests;

pub(super) enum Listing {
    Entries(Vec<Entry>),
    Cached,
}

type Reply = (Pending, io::Result<Listing>);

pub(super) struct Listings<'a> {
    source: &'a dyn FileSource,
    scan: &'a Scan,
    flat: Option<TreeListing>,
    pool: Option<Pool>,
}

impl<'a> Listings<'a> {
    pub(super) fn new(
        root: &'a Location,
        scan: &'a Scan,
        has_cache: bool,
        details: bool,
    ) -> io::Result<Self> {
        let parallel = root.source.parallel_tree_reads();
        let flat = if !parallel {
            root.source.flat_tree(&root.path, &|| scan.check())?
        } else {
            let mut notes = super::ScanNotes {
                detailed: details,
                du: if details { None } else { scan.notes().du },
                ..Default::default()
            };
            // A whole-tree export cannot skip the subtrees already in the cache.
            if root.source.is_elevated() {
                notes.find = Some(itinavis_files::ScanFailure::Elevated);
                if !details {
                    notes.du = notes.find;
                }
                scan.set_method(ScanMethod::Sftp, notes);
                None
            } else if has_cache {
                notes.cached_branches = true;
                scan.set_method(ScanMethod::Sftp, notes);
                None
            } else {
                scan.set_method(ScanMethod::SshFind, notes);
                let mut report = |row| scan.receive(row);
                let tree = root.source.probe_tree(
                    &root.path,
                    None,
                    &|| scan.check(),
                    details.then_some(&mut report),
                );
                if !matches!(tree, Ok(Ok(_))) || scan.is_cancelled() {
                    scan.clear_incoming();
                }
                match tree? {
                    Ok(listing) => Some(listing),
                    Err(reason) => {
                        notes.find = Some(reason);
                        scan.set_method(ScanMethod::Sftp, notes);
                        None
                    }
                }
            }
        };
        scan.check()?;
        let local = (root.source.as_ref() as &dyn std::any::Any).is::<super::LocalFiles>();
        let pool = if flat.is_none() && (parallel || (details && local && scan.threads() > 1)) {
            Some(Pool::new(&root.source, scan)?)
        } else {
            None
        };
        Ok(Self {
            source: root.source.as_ref(),
            scan,
            flat,
            pool,
        })
    }

    pub(super) fn next(
        &mut self,
        pending: &mut Vec<Pending>,
        cached: &HashMap<&Path, &Report>,
    ) -> io::Result<Option<Reply>> {
        self.scan.check()?;
        let reuse = |item: &Pending| {
            item.parent.is_some() && cached.contains_key(item.directory.path.as_path())
        };
        if let Some(pool) = &mut self.pool {
            let result = pool.next(pending, self.scan, reuse)?;
            if let Some((item, _)) = &result {
                self.scan.processing(item.row);
            }
            return Ok(result);
        }
        Ok(pending.pop().map(|item| {
            self.scan.processing(item.row);
            let path = &item.directory.path;
            let listing = if self.source.parallel_tree_reads() {
                // This provider's flat export already verified every path.
                Ok(())
            } else {
                check_folder(self.source, path)
            }
            .and_then(|()| {
                if reuse(&item) {
                    return Ok(Listing::Cached);
                }
                match &mut self.flat {
                    Some(tree) => tree
                        .remove(path)
                        .ok_or_else(|| io::ErrorKind::InvalidData.into()),
                    None => self.source.list_tree(path),
                }
                .map(Listing::Entries)
            });
            (item, listing)
        }))
    }
}

impl Drop for Listings<'_> {
    fn drop(&mut self) {
        if self.flat.is_some() {
            self.scan.clear_incoming();
        }
    }
}

// A directory may have been replaced with a link after its parent was read.
pub(super) fn check_folder(source: &dyn FileSource, path: &Path) -> io::Result<()> {
    if source.is_link(path)? {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

struct Pool {
    requests: Vec<SyncSender<(Pending, bool)>>,
    replies: Receiver<(usize, Reply)>,
    idle: Vec<usize>,
    stopped: Arc<AtomicBool>,
}

impl Pool {
    fn new(source: &Arc<dyn FileSource>, scan: &Scan) -> io::Result<Self> {
        let workers = scan.threads();
        let (send, replies) = mpsc::sync_channel(workers);
        let mut requests = Vec::with_capacity(workers);
        let stopped = Arc::new(AtomicBool::new(false));
        for id in 0..workers {
            let source = source.clone();
            let scan = scan.clone();
            let stopped = stopped.clone();
            let send = send.clone();
            let (request, work) = mpsc::sync_channel::<(Pending, bool)>(1);
            thread::Builder::new()
                .name("tree-reader".into())
                .spawn(move || {
                    let check = || {
                        if stopped.load(Ordering::Relaxed) {
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        scan.check()
                    };
                    while let Ok((item, cached)) = work.recv() {
                        let path = &item.directory.path;
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            check()?;
                            check_folder(source.as_ref(), path)?;
                            check()?;
                            if cached {
                                Ok(Listing::Cached)
                            } else {
                                if source.parallel_tree_reads() {
                                    source.list_checked(path, &check)
                                } else {
                                    source.list_tree(path)
                                }
                                .map(Listing::Entries)
                            }
                        }))
                        .unwrap_or_else(|_| Err(io::Error::other("directory reader failed")));
                        if send.send((id, (item, result))).is_err() {
                            break;
                        }
                    }
                })?;
            requests.push(request);
        }
        Ok(Self {
            requests,
            replies,
            idle: (0..workers).collect(),
            stopped,
        })
    }

    fn next(
        &mut self,
        pending: &mut Vec<Pending>,
        scan: &Scan,
        reuse: impl Fn(&Pending) -> bool,
    ) -> io::Result<Option<Reply>> {
        // A slot remains busy until its reply is consumed, so even a fast
        // producer can never queue more than workers directory listings.
        let mut fill = |idle: &mut Vec<usize>| -> io::Result<()> {
            while let Some(&id) = idle.last()
                && let Some(item) = pending.pop()
            {
                scan.check()?;
                idle.pop();
                scan.start_row(item.row);
                let cached = reuse(&item);
                self.requests[id]
                    .send((item, cached))
                    .map_err(|_| io::ErrorKind::BrokenPipe)?;
            }
            Ok(())
        };
        fill(&mut self.idle)?;
        if self.idle.len() == self.requests.len() {
            return Ok(None);
        }
        loop {
            scan.check()?;
            match self.replies.recv_timeout(Duration::from_millis(25)) {
                Ok((id, reply)) => {
                    self.idle.push(id);
                    fill(&mut self.idle)?;
                    return Ok(Some(reply));
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(io::ErrorKind::BrokenPipe.into()),
            }
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        // Never block a cancelled request on a provider stalled in a
        // network call. Dropping the senders also wakes every idle reader.
        self.stopped.store(true, Ordering::Relaxed);
    }
}
