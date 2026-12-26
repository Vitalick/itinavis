//! Native local files use the same visibility, link and identity rules during
//! navigation, recursive transfers and recovery of a staged copy.
use crate::{Entry, EntryMetadata, Kind};
use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

pub(crate) struct NativeFiles;

pub(crate) trait NativeFileSystem {
    fn same_path(a: &Path, b: &Path) -> bool {
        a == b
    }
    fn validate_name(_name: &OsStr) -> io::Result<()> {
        Ok(())
    }
    fn is_drive_path(_path: &Path) -> bool {
        false
    }
    fn is_link(meta: &fs::Metadata) -> bool;
    fn scanned(path: PathBuf, kind: Kind, size: u64) -> Entry;
    fn entry(path: PathBuf, kind: Kind, size: Option<u64>, meta: Option<&fs::Metadata>) -> Entry;
    fn attach_permissions(_entry: &mut Entry, _meta: &fs::Metadata) {}
    fn rename_new(_from: &Path, _to: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn identity(path: &Path) -> io::Result<u128>;
    fn stage_id(handle: &fs::File) -> io::Result<u128>;
    fn private_stage(options: &mut fs::OpenOptions);
    fn open_for_timestamp(path: &Path) -> io::Result<fs::File>;
    fn set_attributes(path: &Path, info: &EntryMetadata) -> io::Result<()>;
}

/// Compare local path spellings without opening files or resolving links.
/// Remote providers retain their own case and separator rules.
pub fn same_local_path(a: &Path, b: &Path) -> bool {
    NativeFiles::same_path(a, b)
}

pub(crate) fn info(path: &Path) -> io::Result<Option<Entry>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let link = NativeFiles::is_link(&meta);
    let kind = if link {
        Kind::Other
    } else if meta.is_file() {
        Kind::File
    } else if meta.is_dir() {
        Kind::Folder
    } else {
        Kind::Other
    };
    let size = (kind == Kind::File).then_some(meta.len());
    let mut entry = NativeFiles::entry(path.into(), kind, size, Some(&meta));
    entry.attach_metadata(&meta);
    Ok(Some(entry))
}

pub(crate) fn set_info(
    path: &Path,
    info: &EntryMetadata,
    preserve_time: bool,
    preserve_attributes: bool,
) -> io::Result<()> {
    if preserve_time && let Some(modified) = info.modified {
        NativeFiles::open_for_timestamp(path)?.set_modified(modified)?;
    }
    if preserve_attributes {
        NativeFiles::set_attributes(path, info)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FileSource, LocalFiles};

    #[test]
    fn listing_and_transfer_identify_the_same_file_after_rename() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sample");
        let target = dir.path().join("renamed");
        fs::write(&file, b"bytes").unwrap();
        let listed = LocalFiles.list_tree(dir.path()).unwrap().pop().unwrap();
        let entry = LocalFiles.transfer_info(&file).unwrap().unwrap();
        assert_eq!(entry.metadata, listed.metadata);
        assert_eq!(
            (entry.kind, entry.size, entry.hidden, entry.system),
            (listed.kind, listed.size, listed.hidden, listed.system)
        );
        assert!(!LocalFiles.is_link(&file).unwrap());
        let id = NativeFiles::identity(&file).unwrap();
        assert_eq!(
            id,
            NativeFiles::stage_id(&fs::File::open(&file).unwrap()).unwrap()
        );
        LocalFiles.rename_new(&file, &target).unwrap();
        assert_eq!(NativeFiles::identity(&target).unwrap(), id);
        assert!(LocalFiles.transfer_info(&file).unwrap().is_none());
    }

    #[test]
    fn local_comparison_respects_native_case_rules() {
        let name = Path::new("one/file");
        assert!(same_local_path(name, name));
        assert_eq!(same_local_path(name, Path::new("one/FILE")), cfg!(windows));
        assert!(!same_local_path(name, Path::new("other/file")));
    }
}
