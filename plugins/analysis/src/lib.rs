//! Background file analysis. Each request carries its own source and cancellation handle.
use itinavis_files::{Entry, Kind, LocalFiles, Location, ScanFailure};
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
mod listings;
mod live;
pub mod map;
mod rescan;
pub mod search;
mod snapshots;
pub use live::{RowStatus, ScanRow};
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

/// Totals can use a server-side summary. For detailed local maps,
/// `ITINAVIS_SIZE_ANALYZER` can name a trusted executable by absolute path
/// or a path under the application's `plugins/` directory. It takes precedence
/// over installed `size-map` adapters.
///
/// The command receives `--no-gui --max-depth 0 --scan <folder> --export <csv>` and must print
/// one line such as `5 files, 3 folders, 1234 logical bytes, 0 scan errors`.
/// Remote scans always use [FolderSize].
pub fn size_analyzer() -> Box<dyn Analyzer> {
    struct Configured;
    impl Analyzer for Configured {
        fn analyze(&self, location: &Location, scan: &Scan) -> io::Result<Report> {
            FolderSize.analyze(location, scan)
        }

        fn breakdown(&self, location: &Location, scan: &Scan) -> io::Result<Report> {
            Snapshots::default().scan(location, scan, true)
        }
    }
    Box::new(Configured)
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScanMethod {
    #[default]
    Standard,
    SshDu,
    SshFind,
    Sftp,
}

/// Why an SSH command was skipped or discarded for this particular scan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanNotes {
    pub du: Option<ScanFailure>,
    pub find: Option<ScanFailure>,
    pub detailed: bool,
    pub cached_branches: bool,
}

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Report {
    pub notes: ScanNotes,
    pub method: ScanMethod,
    pub progress: Progress,
    /// Only immediate names, never paths to open. Match against the live listing.
    pub sizes: HashMap<OsString, u64>,
    /// Empty for a summary. For a breakdown the root is at index zero.
    pub nodes: Vec<Node>,
    /// Intentional exclusions still appear in a live listing and do not imply a change.
    omitted: HashMap<usize, usize>,
    /// Direct listing errors, separate from errors inherited from descendants.
    skipped: HashMap<usize, u64>,
    #[cfg(unix)]
    directory_ids: HashMap<usize, (u64, u64)>,
    /// The directory at the scan root when this snapshot was taken.
    #[cfg(unix)]
    directory_root: Option<(u64, u64)>,
    /// Physical directories in a local tree, including any reused branches.
    #[cfg(unix)]
    directories: std::collections::HashSet<(u64, u64)>,
    /// A bounded sample. Check progress.skipped for the full count.
    pub issues: Vec<Issue>,
}

impl Report {
    fn count_file(&mut self, bytes: u64, scan: &Scan) -> io::Result<()> {
        let progress = &mut self.progress;
        progress.bytes = progress
            .bytes
            .checked_add(bytes)
            .ok_or(io::ErrorKind::InvalidData)?;
        progress.files += 1;
        if progress.files.is_multiple_of(256) {
            scan.publish(*progress);
        }
        Ok(())
    }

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
        self.fold_tree(scan, imported, &HashMap::new())
    }

    fn fold_tree(
        &mut self,
        scan: &Scan,
        imported: bool,
        remainders: &HashMap<usize, u64>,
    ) -> io::Result<()> {
        for id in (0..self.nodes.len()).rev() {
            scan.check()?;
            if self.nodes[id].kind != Kind::Folder {
                continue;
            }
            let mut children = std::mem::take(&mut self.nodes[id].children);
            let mut known = 0u64;
            let mut complete = self.nodes[id].complete;
            for (index, &child) in children.iter().enumerate() {
                let node = &self.nodes[child];
                known = known
                    .checked_add(node.bytes)
                    .ok_or(io::ErrorKind::InvalidData)?;
                complete &= node.complete;
                if imported && id == 0 && node.kind == Kind::Folder {
                    scan.verify_exported_folder(index, node.complete);
                }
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
                let extra = remainders.get(&id).copied().unwrap_or_default();
                folder.bytes = known.checked_add(extra).ok_or(io::ErrorKind::InvalidData)?;
                complete &= extra == 0;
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
    threads: Option<usize>,
    cancelled: AtomicBool,
    live: Mutex<live::Live>,
}

/// Create a fresh handle per job, cloning it to poll or cancel from the UI.
#[derive(Clone, Debug, Default)]
pub struct Scan(Arc<State>);

impl Scan {
    pub fn with_threads(threads: usize) -> Self {
        Self(Arc::new(State {
            threads: Some(threads.clamp(1, 16)),
            ..State::default()
        }))
    }

    fn threads(&self) -> usize {
        self.0.threads.unwrap_or(4)
    }

    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed)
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
        if (root.source.as_ref() as &dyn std::any::Any).is::<LocalFiles>() {
            return count_local(root, scan);
        }
        if root.source.parallel_tree_reads() && !root.source.is_elevated() {
            scan.check()?;
            scan.set_method(ScanMethod::SshDu, ScanNotes::default());
            let summary = root.source.probe_du(&root.path, &|| scan.check())?;
            scan.check()?;
            if let Ok(total) = summary {
                let progress = Progress {
                    bytes: total.bytes,
                    files: total.files,
                    folders: total.folders,
                    skipped: total.skipped,
                };
                scan.publish(progress);
                return Ok(Report {
                    method: ScanMethod::SshDu,
                    progress,
                    ..Default::default()
                });
            }
            scan.set_method(
                ScanMethod::SshFind,
                ScanNotes {
                    du: summary.err(),
                    ..Default::default()
                },
            );
        }
        walk::<false>(root, scan, HashMap::new())
    }
    fn breakdown(&self, root: &Location, scan: &Scan) -> io::Result<Report> {
        walk::<true>(root, scan, HashMap::new())
    }
}

#[cfg(unix)]
fn directory_id(path: &Path) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((meta.dev(), meta.ino()))
}

/// Consume the OS directory iterator in place. Even a directory containing
/// millions of files retains no per-file state.
fn count_local(root: &Location, scan: &Scan) -> io::Result<Report> {
    let mut report = Report::default();
    let mut pending = vec![root.path.clone()];
    #[cfg(unix)]
    let mut visited = std::collections::HashSet::new();
    while let Some(folder) = pending.pop() {
        scan.check()?;
        // A queued directory may have been replaced by a link since listing.
        #[cfg(unix)]
        let visit = directory_id(&folder).map(|id| visited.insert(id));
        #[cfg(not(unix))]
        let visit = listings::check_folder(root.source.as_ref(), &folder).map(|()| true);
        let listing = match visit {
            Ok(true) => std::fs::read_dir(&folder),
            Ok(false) => continue,
            Err(error) => Err(error),
        };
        let entries = match listing {
            Ok(entries) => entries,
            Err(error) if folder == root.path => return Err(error),
            Err(error) => {
                report.skip(folder, error);
                continue;
            }
        };
        report.progress.folders += 1;
        for item in entries {
            scan.check()?;
            let item = match item {
                Ok(item) => item,
                Err(error) => {
                    report.skip(folder.clone(), error);
                    continue;
                }
            };
            let meta = match item.metadata() {
                Ok(meta) => meta,
                Err(error) => {
                    report.skip(item.path(), error);
                    continue;
                }
            };
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                // Skip every reparse point, including junctions.
                if meta.file_attributes() & 0x400 != 0 {
                    continue;
                }
            }
            if meta.is_file() {
                report.count_file(meta.len(), scan)?;
            } else if meta.is_dir() {
                pending.push(item.path());
            } else if !meta.is_symlink() {
                report.skip(item.path(), io::ErrorKind::Unsupported.into());
            }
        }
        scan.publish(report.progress);
    }
    scan.check()?;
    Ok(report)
}

struct Pending {
    directory: Entry,
    #[cfg(unix)]
    physical: Option<(u64, u64)>,
    parent: Option<usize>,
    /// Immediate child of the scan root, shared by all its descendants.
    row: Option<usize>,
}

fn walk<const DETAILS: bool>(
    root: &Location,
    scan: &Scan,
    cached: HashMap<&Path, &Report>,
) -> io::Result<Report> {
    let mut report = Report::default();
    let start = Entry::posix(root.path.clone(), Kind::Folder, None);
    walk_into::<DETAILS>(root, scan, cached, &mut report, start, None)?;
    if DETAILS {
        report.finish_tree(scan, false)?;
    }
    scan.publish(report.progress);
    Ok(report)
}

fn walk_into<const DETAILS: bool>(
    root: &Location,
    scan: &Scan,
    cached: HashMap<&Path, &Report>,
    report: &mut Report,
    start: Entry,
    parent: Option<usize>,
) -> io::Result<()> {
    scan.check()?;
    #[cfg(unix)]
    let local = (root.source.as_ref() as &dyn std::any::Any).is::<LocalFiles>();
    #[cfg(unix)]
    let physical = if local {
        let id = directory_id(&root.path)?;
        if !report.directories.insert(id) {
            if let Some(parent) = parent {
                *report.omitted.entry(parent).or_default() += 1;
            }
            return Ok(());
        }
        if parent.is_none() {
            report.directory_root = Some(id);
        }
        Some(id)
    } else {
        None
    };
    let mut listings = listings::Listings::new(root, scan, !cached.is_empty(), DETAILS)?;
    report.method = scan.method();
    report.notes = scan.notes();
    let mut pending = vec![Pending {
        directory: start,
        #[cfg(unix)]
        physical,
        parent,
        row: None,
    }];
    #[cfg(unix)]
    let mut cached = cached;
    while let Some((
        Pending {
            directory,
            #[cfg(unix)]
            physical,
            parent,
            row,
        },
        listing,
    )) = listings.next(&mut pending, &cached)?
    {
        let folder = &directory.path;
        scan.check()?;
        let entries = match listing {
            Ok(listings::Listing::Entries(entries)) => entries,
            Ok(listings::Listing::Cached) => {
                let parent = parent.ok_or(io::ErrorKind::InvalidData)?;
                let branch = cached[folder.as_path()];
                report.attach(parent, &directory, branch, scan)?;
                scan.end_row(report.progress, 0, !branch.nodes[0].complete);
                continue;
            }
            Err(error) if *folder == root.path => return Err(error),
            Err(error) => {
                if let Some(id) = parent {
                    report.nodes[id].complete = false;
                    *report.skipped.entry(id).or_default() += 1;
                }
                report.skip(directory.path, error);
                scan.end_row(report.progress, 0, true);
                continue;
            }
        };
        report.progress.folders += 1;
        let id = DETAILS.then(|| report.add_node(parent, &directory));
        #[cfg(unix)]
        if let (Some(id), Some(physical)) = (id, physical) {
            report.directory_ids.insert(id, physical);
        }
        let skipped = report.progress.skipped;
        let queued = pending.len();
        for entry in entries {
            scan.check()?;
            if entry.path.parent() != Some(folder.as_path()) || entry.path.file_name().is_none() {
                report.skip(entry.path, io::ErrorKind::InvalidData.into());
                continue;
            }
            match (entry.kind, entry.size) {
                (Kind::Folder, _) => {
                    // Claim before queuing so parallel readers never walk two
                    // aliases of the same directory (e.g. APFS firmlinks).
                    #[cfg(unix)]
                    let physical = if local {
                        match report.visit_directory(&entry.path, &mut cached) {
                            Ok(Some(physical)) => Some(physical),
                            Ok(None) => {
                                if let Some(id) = id {
                                    *report.omitted.entry(id).or_default() += 1;
                                }
                                continue;
                            }
                            Err(error) => {
                                report.skip(entry.path, error);
                                continue;
                            }
                        }
                    } else {
                        None
                    };
                    pending.push(Pending {
                        #[cfg(unix)]
                        physical,
                        directory: Entry {
                            size: None,
                            ..entry
                        },
                        parent: id,
                        row,
                    });
                }
                (Kind::File, Some(bytes)) => {
                    if id.is_some() {
                        report.add_node(id, &entry);
                    }
                    report.count_file(bytes, scan)?;
                }
                (Kind::File, None) => report.skip(entry.path, io::ErrorKind::InvalidData.into()),
                (Kind::Other, _) => match entry
                    .metadata
                    .symlink
                    .map_or_else(|| root.source.is_link(&entry.path), Ok)
                {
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
            if report.progress.skipped > skipped {
                report.skipped.insert(id, report.progress.skipped - skipped);
            }
            if id == 0 {
                scan.start_rows(&mut pending, report)?;
            }
        }
        scan.end_row(report.progress, pending.len() - queued, false);
    }
    scan.clear_incoming();
    scan.check()
}
