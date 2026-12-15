//! The worker walks each search scope independently. Only the chosen provider
//! sees file names, including when a saved query is reused on a remote pane.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::time::{Instant, SystemTime};

#[derive(PartialOrd, Ord, PartialEq, Eq)]
struct Group {
    name: Option<String>,
    size: Option<u64>,
    modified: Option<SystemTime>,
}

struct Runner {
    root: Location,
    options: PaneOptions,
    q: Query,
    scan: Scan,
    send: async_channel::Sender<Batch>,
    batch: Batch,
    count: usize,
    tick: Instant,
    candidates: BTreeMap<Group, Vec<PathBuf>>,
    seen: Option<HashSet<PathBuf>>,
}

pub(super) fn walk(
    root: Location,
    options: PaneOptions,
    q: Query,
    scan: Scan,
    send: async_channel::Sender<Batch>,
) {
    let mut runner = Runner {
        root,
        options,
        q,
        scan,
        send,
        batch: Batch::default(),
        count: 0,
        tick: Instant::now(),
        candidates: BTreeMap::new(),
        seen: None,
    };
    runner.run();
    if !runner.scan.is_cancelled() {
        let _ = runner.send.send_blocking(runner.batch);
    }
}

impl Runner {
    fn skipped(&mut self, e: io::Error) {
        self.batch.skipped += 1;
        self.batch.problem.get_or_insert_with(|| e.to_string());
    }

    fn keep_going(&mut self) -> bool {
        if self.scan.is_cancelled() || self.send.is_closed() {
            return false;
        }
        if self.count >= MAX_RESULTS {
            self.batch.limited = true;
            return false;
        }
        if self.batch.hits.len() >= 256 || self.tick.elapsed() >= Duration::from_millis(100) {
            if self
                .send
                .send_blocking(std::mem::take(&mut self.batch))
                .is_err()
            {
                return false;
            }
            self.tick = Instant::now();
        }
        true
    }

    fn search_list(&self, name: &str) -> io::Result<Vec<PathBuf>> {
        let path = directory(&self.root, name).ok_or(io::ErrorKind::InvalidInput)?;
        let base = self
            .root
            .at(path.parent().ok_or(io::ErrorKind::InvalidInput)?.to_owned());
        let mut bytes = Vec::new();
        let mut input = self.root.source.open(&path)?;
        let mut block = vec![0; BLOCK];
        while !self.scan.is_cancelled() {
            let n = input.read(&mut block)?;
            if n == 0 {
                break;
            }
            if bytes.len() + n > 4 * 1024 * 1024 {
                return Err(io::Error::other(label("search_list_large")));
            }
            bytes.extend_from_slice(&block[..n]);
        }
        let (text, _, errors) = encoding_rs::UTF_8.decode(&bytes);
        let text = if errors {
            encoding_rs::WINDOWS_1251.decode(&bytes).0
        } else {
            text
        };
        let mut paths = Vec::new();
        for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if paths.len() >= MAX_RESULTS {
                return Err(io::Error::other(label("search_list_large")));
            }
            paths.push(directory(&base, line).ok_or(io::ErrorKind::InvalidInput)?);
        }
        Ok(paths)
    }

    fn run(&mut self) {
        #[cfg(windows)]
        if self.q.index.is_some() {
            if let Err(e) = self.indexed() {
                self.skipped(e);
            }
            return;
        }
        let mut scopes = Vec::new();
        if self.q.roots.is_empty() {
            scopes.push(self.root.path.clone());
        }
        for name in std::mem::take(&mut self.q.roots) {
            if !self.keep_going() {
                return;
            }
            if let Some(list) = name.strip_prefix('@') {
                match self.search_list(list) {
                    Ok(paths) => scopes.extend(paths),
                    Err(e) => self.skipped(e),
                }
            } else if let Some(dir) = directory(&self.root, &name) {
                scopes.push(dir);
            } else {
                self.skipped(io::Error::other(label("search_bad_root")));
            }
            if scopes.len() > MAX_RESULTS {
                self.skipped(io::Error::other(label("search_list_large")));
                return;
            }
        }
        let mut roots = HashSet::new();
        scopes.retain(|p| roots.insert(p.clone()));
        self.seen = (scopes.len() > 1).then(HashSet::new);
        for scope in scopes {
            if !self.keep_going() {
                return;
            }
            if scope != self.root.path && scope.parent().is_some() {
                match self.root.source.transfer_info(&scope) {
                    Ok(Some(entry)) if entry.kind == Kind::File => {
                        self.candidate(entry, scope.parent().unwrap_or(&scope));
                        continue;
                    }
                    Ok(Some(entry)) if entry.kind == Kind::Other => continue,
                    _ => {}
                }
            }
            let mut pending = vec![(scope.clone(), 0usize)];
            while let Some((dir, depth)) = pending.pop() {
                if !self.keep_going() {
                    return;
                }
                let items = match self.root.source.list_tree(&dir) {
                    Ok(items) => items,
                    Err(e) => {
                        self.skipped(e);
                        continue;
                    }
                };
                for item in items {
                    if !self.keep_going() {
                        return;
                    }
                    if item.kind == Kind::Other || !self.q.visible(&item, self.options) {
                        continue;
                    }
                    if item.path.parent() != Some(&dir) || item.path.file_name().is_none() {
                        self.batch.skipped += 1;
                        continue;
                    }
                    if depth == 0 && self.q.rules.selected && !self.q.selection.contains(&item.path)
                    {
                        continue;
                    }
                    let relative = item.path.strip_prefix(&scope).unwrap_or(&item.path);
                    if item.kind == Kind::Folder {
                        if !self.q.descend(relative) {
                            continue;
                        }
                        if depth < self.q.depth {
                            pending.push((item.path.clone(), depth + 1));
                        }
                    }
                    self.candidate(item, &scope);
                }
            }
        }
        if self.q.rules.duplicates() && self.keep_going() {
            self.duplicates();
        }
    }

    #[cfg(windows)]
    fn indexed(&mut self) -> io::Result<()> {
        let scope = index::Scope::new(&self.root)?;
        let exe = self.q.index.as_ref().ok_or(io::ErrorKind::InvalidInput)?;
        let output = exe.run(&scope, &self.scan)?;
        let base = self.root.path.clone();
        self.seen = Some(HashSet::new());
        for line in output.trim_start_matches('\u{feff}').lines() {
            if !self.keep_going() {
                return Ok(());
            }
            match scope.candidate(Path::new(line), &self.q, self.options) {
                Ok(Some((entry, _guards))) => self.candidate(entry, &base),
                Ok(None) => self.batch.visited += 1,
                Err(_) => self.batch.skipped += 1,
            }
        }
        if self.q.rules.duplicates() && self.keep_going() {
            self.duplicates();
        }
        Ok(())
    }

    fn candidate(&mut self, item: Entry, scope: &Path) {
        let relative = item.path.strip_prefix(scope).unwrap_or(&item.path);
        self.batch.visited += 1;
        let archive = self.q.archives && item.kind == Kind::File && archives::supported(&item.path);
        let match_entry = self.q.accepts_at(&item, relative);
        if !archive && !match_entry {
            return;
        }
        if let Some(seen) = &mut self.seen
            && !seen.insert(item.path.clone())
        {
            return;
        }
        if archive {
            self.count += archives::search(
                &self.root.at(scope.to_owned()),
                &item,
                &self.q,
                self.options,
                &self.scan,
                &mut self.batch,
                MAX_RESULTS - self.count,
            );
            if self.q.text.is_some() || self.count >= MAX_RESULTS || self.scan.is_cancelled() {
                return;
            }
        }
        if !match_entry {
            return;
        }
        if let Some(text) = &self.q.text {
            match self
                .root
                .source
                .open(&item.path)
                .and_then(|input| contains(input, text, &self.scan))
            {
                Ok(true) => {}
                Ok(false) => return,
                Err(e) => {
                    self.skipped(e);
                    return;
                }
            }
        }
        let r = self.q.rules;
        if !r.duplicates() {
            self.batch.hits.push(item.path);
            self.count += 1;
            return;
        }
        if (r.dup_size && item.size.is_none()) || (r.dup_time && item.metadata.modified.is_none()) {
            self.batch.skipped += 1;
            return;
        }
        let name = r.dup_name.then(|| {
            let value = if r.ignore_extension {
                item.path.file_stem()
            } else {
                item.path.file_name()
            };
            let text = value.unwrap_or_default().to_string_lossy();
            if r.case {
                text.into_owned()
            } else {
                text.to_lowercase()
            }
        });
        let key = Group {
            name,
            size: if r.dup_size { item.size } else { None },
            modified: if r.dup_time {
                item.metadata.modified
            } else {
                None
            },
        };
        self.candidates.entry(key).or_default().push(item.path);
    }

    fn duplicates(&mut self) {
        let mut buffer = vec![0; BLOCK];
        for (_, paths) in std::mem::take(&mut self.candidates) {
            if !self.keep_going() {
                return;
            }
            if paths.len() < 2 {
                continue;
            }
            if !self.q.rules.dup_content {
                if !self.publish_group(paths) {
                    return;
                }
                continue;
            }
            let mut by_hash = BTreeMap::<[u8; 32], Vec<PathBuf>>::new();
            for path in paths {
                if !self.keep_going() {
                    return;
                }
                // Duplicate hashes are read later, after the first path guard
                // has been released. Validate and pin the candidate again.
                #[cfg(windows)]
                let _pins = if self.q.index.is_some() {
                    let checked = index::Scope::new(&self.root)
                        .and_then(|scope| scope.candidate(&path, &self.q, self.options));
                    match checked {
                        Ok(Some((item, pins))) if item.kind == Kind::File => Some(pins),
                        _ => {
                            self.batch.skipped += 1;
                            continue;
                        }
                    }
                } else {
                    None
                };
                let digest = self.root.source.open(&path).and_then(|mut reader| {
                    let mut sha = Sha256::new();
                    loop {
                        if self.scan.is_cancelled() {
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        let n = reader.read(&mut buffer)?;
                        if n == 0 {
                            return Ok(sha.finalize().into());
                        }
                        sha.update(&buffer[..n]);
                    }
                });
                match digest {
                    Ok(hash) => by_hash.entry(hash).or_default().push(path),
                    Err(e) => self.skipped(e),
                }
            }
            for (_, group) in by_hash {
                if group.len() > 1 && !self.publish_group(group) {
                    return;
                }
            }
        }
    }

    fn publish_group(&mut self, mut group: Vec<PathBuf>) -> bool {
        group.sort_unstable();
        if MAX_RESULTS - self.count < 2 {
            self.batch.limited = true;
            return false;
        }
        for path in group {
            if !self.keep_going() {
                return false;
            }
            self.batch.hits.push(path);
            self.count += 1;
        }
        true
    }
}
