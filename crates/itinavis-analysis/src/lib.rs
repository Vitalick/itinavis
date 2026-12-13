//! Background file analysis. Each request carries its own source and cancellation handle.
use itinavis_files::{Entry, Kind, Location};
use std::{
    collections::HashMap,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

mod command;
pub mod search;
mod snapshots;
pub use snapshots::Snapshots;

#[cfg(test)]
mod tests;

/// Implement this interface to add a file or directory analyzer. Run it on a worker.
pub trait Analyzer: Send + Sync {
    /// Return a partial report for inaccessible children. Root failures are errors.
    fn analyze(&self, location: &Location, scan: &Scan) -> io::Result<Report>;

    /// Include a directory snapshot and logical bytes for each immediate child.
    fn breakdown(&self, location: &Location, scan: &Scan) -> io::Result<Report> {
        FolderSize.breakdown(location, scan)
    }
}

/// Select the built-in analyzer unless `ITINAVIS_SIZE_ANALYZER` names a trusted
/// executable by absolute path. Only local folders are passed to it.
///
/// The command receives `--no-gui --max-depth 0 --scan <folder>` and must print
/// one line such as `5 files, 3 folders, 1234 logical bytes, 0 scan errors`.
/// A breakdown also requests a temporary CSV export. Remote scans always use [FolderSize].
pub fn size_analyzer() -> Box<dyn Analyzer> {
    match command::SizeCommand::configured() {
        Some(command) => Box::new(command),
        None => Box::new(FolderSize),
    }
}

/// Logical bytes per file name. The folder count includes the root.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Progress {
    pub bytes: u64,
    pub files: u64,
    pub folders: u64,
    /// Unreadable entries or subtrees. Intentional link exclusions are not errors.
    pub skipped: u64,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct Issue {
    pub path: PathBuf,
    pub error: io::Error,
}

/// One snapshot entry. Indices are local to the containing [Report].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// Only the root has no parent.
    pub parent: Option<usize>,
    /// Original file name, without any UI decoration.
    pub name: OsString,
    pub kind: Kind,
    /// Visibility on the source at scan time, independent of the file name on Windows.
    pub hidden: bool,
    pub system: bool,
    pub modified: Option<std::time::SystemTime>,
    /// Logical size, including a directory's descendants exactly once.
    pub bytes: u64,
    /// Ordered by decreasing size, then decreasing name.
    pub children: Vec<usize>,
    /// False if the subtree has omissions, including any unaccounted bytes.
    pub complete: bool,
}

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Report {
    pub progress: Progress,
    /// Only immediate names, never paths to open. Match against the live listing.
    pub sizes: HashMap<OsString, u64>,
    /// Empty for a summary. For a breakdown the root is at index zero.
    pub nodes: Vec<Node>,
    /// Intentional exclusions still appear in a live listing and do not imply a change.
    omitted: HashMap<usize, usize>,
    /// A bounded sample. Check progress.skipped for the full count.
    pub issues: Vec<Issue>,
}

impl Report {
    /// Return the snapshot path below the root. Revalidate it on the live source before use.
    ///
    /// # Panics
    /// Panics if `id` is not an index in this report.
    pub fn relative_path(&self, id: usize) -> PathBuf {
        self.path_below(0, id)
    }

    /// Path within a cached subtree. Both indices must belong to this report.
    pub fn path_below(&self, root: usize, mut id: usize) -> PathBuf {
        let mut names = Vec::new();
        while id != root
            && let Some(parent) = self.nodes[id].parent
        {
            names.push(&self.nodes[id].name);
            id = parent;
        }
        names.into_iter().rev().collect()
    }

    pub fn skip(&mut self, path: PathBuf, error: io::Error) {
        self.progress.skipped += 1;
        self.record_issue(path, error);
    }

    fn record_issue(&mut self, path: PathBuf, error: io::Error) {
        if self.issues.len() < 32 {
            self.issues.push(Issue { path, error });
        }
    }

    fn add_node(&mut self, parent: Option<usize>, entry: &Entry) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            parent,
            name: entry.path.file_name().unwrap_or_default().into(),
            kind: entry.kind,
            hidden: entry.hidden,
            system: entry.system,
            modified: entry.metadata.modified,
            bytes: entry.size.unwrap_or_default(),
            children: Vec::new(),
            complete: true,
        });
        if let Some(parent) = parent {
            self.nodes[parent].children.push(id);
        }
        id
    }

    // Both producers insert parents first. Fold bottom-up without recursion or further I/O.
    fn finish_tree(&mut self, scan: &Scan, imported: bool) -> io::Result<()> {
        for id in (0..self.nodes.len()).rev() {
            scan.check()?;
            if self.nodes[id].kind != Kind::Folder {
                continue;
            }
            let mut children = std::mem::take(&mut self.nodes[id].children);
            let mut known = 0u64;
            let mut complete = self.nodes[id].complete;
            for &child in &children {
                let node = &self.nodes[child];
                known = known
                    .checked_add(node.bytes)
                    .ok_or(io::ErrorKind::InvalidData)?;
                complete &= node.complete;
            }
            children.sort_unstable_by(|&a, &b| {
                let (a, b) = (&self.nodes[a], &self.nodes[b]);
                b.bytes.cmp(&a.bytes).then_with(|| b.name.cmp(&a.name))
            });
            let folder = &mut self.nodes[id];
            // A previously scanned branch can contain an imported byte remainder.
            if imported || folder.bytes > 0 {
                if known > folder.bytes {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                complete &= known == folder.bytes;
            } else {
                folder.bytes = known;
            }
            folder.complete = complete;
            folder.children = children;
        }
        self.nodes[0].complete &= self.progress.skipped == 0;
        for &id in &self.nodes[0].children {
            let child = &self.nodes[id];
            self.sizes.insert(child.name.clone(), child.bytes);
        }
        scan.check()
    }
}

#[derive(Debug, Default)]
struct State {
    cancelled: AtomicBool,
    progress: Mutex<Progress>,
}

/// Create a fresh handle per job, cloning it to poll or cancel from the UI.
#[derive(Clone, Debug, Default)]
pub struct Scan(Arc<State>);

impl Scan {
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed)
    }

    pub fn progress(&self) -> Progress {
        *self.0.progress.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Publish an inexpensive snapshot, never holding the lock across I/O.
    pub fn publish(&self, progress: Progress) {
        *self.0.progress.lock().unwrap_or_else(|e| e.into_inner()) = progress;
    }

    fn check(&self) -> io::Result<()> {
        if self.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }
}

/// Count regular files beneath a directory using only source metadata.
/// Link targets are excluded. Hard-linked files are counted once per name.
#[derive(Debug, Default)]
pub struct FolderSize;

impl Analyzer for FolderSize {
    fn analyze(&self, root: &Location, scan: &Scan) -> io::Result<Report> {
        walk(root, scan, false, &HashMap::new())
    }
    fn breakdown(&self, root: &Location, scan: &Scan) -> io::Result<Report> {
        walk(root, scan, true, &HashMap::new())
    }
}

fn walk(
    root: &Location,
    scan: &Scan,
    details: bool,
    cached: &HashMap<&Path, &Report>,
) -> io::Result<Report> {
    let start = Entry::posix(root.path.clone(), Kind::Folder, None);
    let mut flat = root.source.flat_tree(&root.path, &|| scan.check())?;
    let mut pending = vec![(start, None::<usize>)];
    let mut report = Report::default();
    while let Some((directory, parent)) = pending.pop() {
        let folder = &directory.path;
        scan.check()?;
        // Recheck the directory immediately before descent. Queued folders
        // may have been replaced by links since their parent was listed.
        let listing = match root.source.is_link(folder) {
            Ok(false) => {
                if let Some(parent) = parent
                    && let Some(branch) = cached.get(folder.as_path())
                {
                    report.attach(parent, &directory, branch, scan)?;
                    continue;
                }
                match &mut flat {
                    Some(listing) => listing
                        .remove(folder)
                        .ok_or_else(|| io::ErrorKind::InvalidData.into()),
                    None => root.source.list_tree(folder),
                }
            }
            Ok(true) => Err(io::ErrorKind::InvalidInput.into()),
            Err(error) => Err(error),
        };
        scan.check()?;
        let entries = match listing {
            Ok(entries) => entries,
            Err(error) if *folder == root.path => return Err(error),
            Err(error) => {
                if let Some(id) = parent {
                    report.nodes[id].complete = false;
                }
                report.skip(directory.path, error);
                continue;
            }
        };
        report.progress.folders += 1;
        let id = details.then(|| report.add_node(parent, &directory));
        let skipped = report.progress.skipped;
        for entry in entries {
            scan.check()?;
            if entry.path.parent() != Some(folder.as_path()) || entry.path.file_name().is_none() {
                report.skip(entry.path, io::ErrorKind::InvalidData.into());
                continue;
            }
            match (entry.kind, entry.size) {
                (Kind::Folder, _) => pending.push((
                    Entry {
                        size: None,
                        ..entry
                    },
                    id,
                )),
                (Kind::File, Some(bytes)) => {
                    if id.is_some() {
                        report.add_node(id, &entry);
                    }
                    let progress = &mut report.progress;
                    progress.bytes = progress
                        .bytes
                        .checked_add(bytes)
                        .ok_or(io::ErrorKind::InvalidData)?;
                    progress.files += 1;
                    if progress.files.is_multiple_of(256) {
                        scan.publish(*progress);
                    }
                }
                (Kind::File, None) => report.skip(entry.path, io::ErrorKind::InvalidData.into()),
                (Kind::Other, _) => match root.source.is_link(&entry.path) {
                    Ok(true) => {
                        if let Some(id) = id {
                            *report.omitted.entry(id).or_default() += 1;
                        }
                    }
                    Ok(false) => report.skip(entry.path, io::ErrorKind::Unsupported.into()),
                    Err(error) => report.skip(entry.path, error),
                },
            }
        }
        if let Some(id) = id {
            report.nodes[id].complete = report.progress.skipped == skipped;
        }
        scan.publish(report.progress);
    }
    scan.check()?;
    if details {
        report.finish_tree(scan, false)?;
    }
    scan.publish(report.progress);
    Ok(report)
}
