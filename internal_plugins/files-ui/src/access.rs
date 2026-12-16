//! Only fall back when the drive itself cannot be listed. A missing or
//! protected child must leave the previous folder and its cursor alone.
use super::*;
use itinavis_files::{FileSource, LocalFiles, drives};
use std::path::{Component, Prefix};

pub(super) fn available_drive(path: &Path) -> Option<(PathBuf, Vec<Entry>)> {
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    let (Prefix::Disk(disk) | Prefix::VerbatimDisk(disk)) = prefix.kind() else {
        return None;
    };
    let root = path.ancestors().last()?;
    if !path.is_absolute() || std::fs::read_dir(root).is_ok() {
        return None;
    }
    drives::list().ok()?.into_iter().find_map(|drive| {
        let Component::Prefix(p) = drive.root.components().next()? else {
            return None;
        };
        if matches!(p.kind(),Prefix::Disk(other) if other.eq_ignore_ascii_case(&disk)) {
            return None;
        }
        LocalFiles
            .list(&drive.root)
            .ok()
            .map(|entries| (drive.root, entries))
    })
}

#[::core::prelude::v1::test]
fn failed_child_does_not_change_drives() {
    let dir = tempfile::tempdir().unwrap();
    assert!(available_drive(&dir.path().join("missing")).is_none());
    assert!(available_drive(Path::new(r"\\server\share")).is_none());
}
