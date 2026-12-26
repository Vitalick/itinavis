//! Protect local walks against links and repeated physical directories.
use super::{Location, Report};
use std::{collections::HashMap, fs::Metadata, io, path::Path};

#[cfg(unix)]
mod unix;
#[cfg(not(unix))]
mod windows;
#[cfg(all(test, target_os = "macos"))]
pub(super) use unix::directory_id;
#[cfg(unix)]
pub(super) use unix::{Directories, DirectoryId};
#[cfg(not(unix))]
pub(super) use windows::{Directories, DirectoryId};

pub(super) trait DirectoryScan {
    /// Check a queued directory again before reading a summary.
    fn visit_summary(&mut self, root: &Location, folder: &Path) -> io::Result<bool>;
    fn skip_entry(_: &Metadata) -> bool {
        false
    }

    /// Claim a directory before scheduling the listing. None means it was already counted.
    fn visit_directory(
        &mut self,
        path: &Path,
        cached: &mut HashMap<&Path, &Report>,
    ) -> io::Result<Option<DirectoryId>>;

    fn set_root(&mut self, _physical: DirectoryId) {}
    fn record(&mut self, _node: usize, _physical: DirectoryId) {}
    fn attach(&mut self, _branch: &Self, _offset: usize) {}
    fn restore(&self, _node: usize, _next: &mut Self, _new: usize) {}
}

#[test]
fn summary_rechecks_queued_folders() {
    use itinavis_files::LocalFiles;
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: std::sync::Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let folder = root.path.join("child");
    std::fs::create_dir(&folder).unwrap();
    let mut directories = Directories::default();
    assert!(directories.visit_summary(&root, &folder).unwrap());
    std::fs::remove_dir(&folder).unwrap();
    assert!(directories.visit_summary(&root, &folder).is_err());
}
