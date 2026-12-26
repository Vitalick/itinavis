use super::*;

impl NativeFileSystem for NativeFiles {
    fn entry(path: PathBuf, kind: Kind, size: Option<u64>, _meta: Option<&fs::Metadata>) -> Entry {
        Entry::posix(path, kind, size)
    }

    fn scanned(path: PathBuf, kind: Kind, size: u64) -> Entry {
        Entry::posix(path, kind, Some(size))
    }

    fn is_link(meta: &fs::Metadata) -> bool {
        meta.is_symlink()
    }

    fn attach_permissions(entry: &mut Entry, meta: &fs::Metadata) {
        use std::os::unix::fs::MetadataExt;
        entry.metadata.permissions = Some(meta.mode() & 0o7777);
        entry.metadata.uid = Some(meta.uid());
        entry.metadata.gid = Some(meta.gid());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(Into::into)
    }

    fn identity(path: &Path) -> io::Result<u128> {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(path)?;
        Ok((u128::from(meta.dev()) << 64) | u128::from(meta.ino()))
    }

    fn stage_id(handle: &fs::File) -> io::Result<u128> {
        use std::os::unix::fs::MetadataExt;
        let m = handle.metadata()?;
        if !m.is_file() || m.nlink() != 1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok((u128::from(m.dev()) << 64) | u128::from(m.ino()))
    }

    fn private_stage(options: &mut fs::OpenOptions) {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    fn open_for_timestamp(path: &Path) -> io::Result<fs::File> {
        fs::File::open(path)
    }

    fn set_attributes(path: &Path, info: &EntryMetadata) -> io::Result<()> {
        if let Some(mode) = info.permissions {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o777))?;
        }

        Ok(())
    }
}
