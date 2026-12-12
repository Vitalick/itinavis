//! Background file analysis. Each request carries its own source and cancellation handle.
use itinavis_files::{Kind, Location};
use std::{
    collections::HashMap,
    ffi::OsString,
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

mod command;

#[cfg(test)]
mod tests;

/// Implement this interface to add a file or directory analyzer. Run it on a worker.
pub trait Analyzer: Send + Sync {
    /// Return a partial report for inaccessible children. Root failures are errors.
    fn analyze(&self, location: &Location, scan: &Scan) -> io::Result<Report>;

    /// Include logical bytes for each immediate child in the size map.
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
    match std::env::var_os("ITINAVIS_SIZE_ANALYZER").filter(|p| !p.is_empty()) {
        Some(path) => Box::new(command::SizeCommand(path.into())),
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

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Report {
    pub progress: Progress,
    /// Only immediate names, never paths to open. Match against the live listing.
    pub sizes: HashMap<OsString, u64>,
    /// A bounded sample. Check progress.skipped for the full count.
    pub issues: Vec<Issue>,
}

impl Report {
    pub fn skip(&mut self, path: PathBuf, error: io::Error) {
        self.progress.skipped += 1;
        if self.issues.len() < 32 {
            self.issues.push(Issue { path, error });
        }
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
        walk(root, scan, false)
    }
    fn breakdown(&self, root: &Location, scan: &Scan) -> io::Result<Report> {
        walk(root, scan, true)
    }
}

fn walk(root: &Location, scan: &Scan, details: bool) -> io::Result<Report> {
    let mut pending = vec![root.path.clone()];
    let mut report = Report::default();
    while let Some(folder) = pending.pop() {
        scan.check()?;
        // Recheck the directory immediately before descent. Queued folders
        // may have been replaced by links since their parent was listed.
        let listing = root.source.is_link(&folder).and_then(|link| {
            if link {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            root.source.list_tree(&folder)
        });
        scan.check()?;
        let entries = match listing {
            Ok(entries) => entries,
            Err(error) if folder == root.path => return Err(error),
            Err(error) => {
                report.skip(folder, error);
                continue;
            }
        };
        report.progress.folders += 1;
        let top = folder
            .strip_prefix(&root.path)
            .ok()
            .and_then(|p| p.iter().next());
        let before = report.progress.bytes;
        for entry in entries {
            scan.check()?;
            let path = entry.path;
            if path.parent() != Some(folder.as_path()) || path.file_name().is_none() {
                report.skip(path, io::ErrorKind::InvalidData.into());
                continue;
            }
            match (entry.kind, entry.size) {
                (Kind::Folder, _) => pending.push(path),
                (Kind::File, Some(bytes)) => {
                    if details && top.is_none() {
                        report
                            .sizes
                            .insert(path.file_name().unwrap_or_default().into(), bytes);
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
                (Kind::File, None) => report.skip(path, io::ErrorKind::InvalidData.into()),
                (Kind::Other, _) => match root.source.is_link(&path) {
                    Ok(true) => {}
                    Ok(false) => report.skip(path, io::ErrorKind::Unsupported.into()),
                    Err(error) => report.skip(path, error),
                },
            }
        }
        if details && let Some(name) = top {
            *report.sizes.entry(name.to_owned()).or_default() += report.progress.bytes - before;
        }
        scan.publish(report.progress);
    }
    scan.check()?;
    scan.publish(report.progress);
    Ok(report)
}
