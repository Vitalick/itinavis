use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::host::{Plugin, dispatch};
use crate::sftp as abi;
use itinavis_files::{
    Entry, EntryMetadata, FileSource, FolderSummary, Kind, Listing, ScanFailure, ServerResult,
    TextMatches, TreeListing, TreeUpdate,
};
use russh_sftp::{
    client::error::Error,
    protocol::{FileAttributes, FileType, OpenFlags, StatusCode},
};
use tokio::runtime::Runtime;
mod session;
pub(super) use session::Session;
mod copy;
mod listing;
mod search;
mod tree;

// Classify a failure for callers without losing the server's diagnostic.
// Decisions about exclusive creation and overwrite always use raw replies.
fn sftp_error(error: Error) -> io::Error {
    let Error::Status(status) = &error else {
        return error.into();
    };
    let kind = match dispatch(Plugin::Sftp, abi::STATUS, status.status_code as u64) {
        Ok(abi::UNEXPECTED_EOF) => io::ErrorKind::UnexpectedEof,
        Ok(abi::NOT_FOUND) => io::ErrorKind::NotFound,
        Ok(abi::PERMISSION_DENIED) => io::ErrorKind::PermissionDenied,
        Ok(abi::INVALID_DATA) => io::ErrorKind::InvalidData,
        Ok(abi::NOT_CONNECTED) => io::ErrorKind::NotConnected,
        Ok(abi::CONNECTION_LOST) => io::ErrorKind::ConnectionReset,
        Ok(abi::UNSUPPORTED) => io::ErrorKind::Unsupported,
        _ => io::ErrorKind::Other,
    };
    io::Error::new(kind, error)
}

pub(super) struct Remote {
    pub connection: super::Connection,
    pub home: PathBuf,
    pub copier: copy::Copier,
    pub elevated: bool,
    pub sftp: Session,
    pub runtime: Arc<Runtime>,
}

pub(super) fn login_path(path: String) -> io::Result<PathBuf> {
    if path.contains('\\') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let path = PathBuf::from(path);
    wire(&path)?;
    Ok(path)
}

// Remote paths are absolute POSIX paths even when PathBuf::join added a
// Windows separator. Avoid lossy conversions to another file's name.
fn wire(path: &Path) -> io::Result<String> {
    let path = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    #[cfg(windows)]
    let path = path.replace('\\', "/");
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['\\', '\0'])
        || path.split('/').any(|p| matches!(p, "." | ".."))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(path.to_string())
}

fn child(folder: &Path, name: &str) -> io::Result<PathBuf> {
    if name.contains(['/', '\\', '\0']) || Path::new(name).file_name() != Some(name.as_ref()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(folder.join(name))
}

impl Remote {
    // A sudo upload creates its temporary file as root. Retain the destination's
    // owner on replacement, without restoring privilege bits on changed data.
    // Issue FSETSTAT on the checked handle, not a second lookup of the path.
    fn retain_owner(&self, staged: &Path, target: &Path) -> io::Result<()> {
        let staged = wire(staged)?;
        let target = wire(target)?;
        self.runtime.block_on(async {
            let old = self
                .sftp
                .symlink_metadata(target)
                .await
                .map_err(sftp_error)?;
            let new = self
                .sftp
                .symlink_metadata(&staged)
                .await
                .map_err(sftp_error)?;
            if old.file_type() != FileType::File || new.file_type() != FileType::File {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let (Some(uid), Some(gid), Some(mode)) = (old.uid, old.gid, new.permissions) else {
                return Err(io::ErrorKind::Unsupported.into());
            };
            if new.uid == Some(uid) && new.gid == Some(gid) && mode & 0o7000 == 0 {
                return Ok(());
            }
            let raw = &self.sftp.raw;
            let file = raw
                .open(&staged, OpenFlags::READ, FileAttributes::empty())
                .await
                .map_err(sftp_error)?
                .handle;
            let result = async {
                if !copy::same_file(&new, &raw.fstat(&file).await.map_err(sftp_error)?.attrs) {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                raw.fsetstat(
                    &file,
                    FileAttributes {
                        uid: Some(uid),
                        gid: Some(gid),
                        permissions: Some(mode & 0o777),
                        ..Default::default()
                    },
                )
                .await
                .map_err(sftp_error)
            }
            .await;
            result.and(raw.close(file).await.map(|_| ()).map_err(sftp_error))
        })
    }

    fn new_target(&self, path: &Path) -> io::Result<String> {
        let target = wire(path)?;
        match self.runtime.block_on(self.sftp.symlink_metadata(&target)) {
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(Error::Status(s)) if s.status_code == StatusCode::NoSuchFile => Ok(target),
            Err(error) => Err(sftp_error(error)),
        }
    }
}

fn listed_entry(path: PathBuf, metadata: &FileAttributes) -> Entry {
    let (kind, size) = match metadata.file_type() {
        FileType::Dir => (Kind::Folder, None),
        FileType::File => (Kind::File, metadata.size),
        FileType::Symlink | FileType::Other => (Kind::Other, None),
    };
    let mut entry = Entry::posix(path, kind, size);
    entry.metadata = itinavis_files::EntryMetadata {
        symlink: (metadata.file_type() == FileType::Symlink).then_some(true),
        modified: metadata.mtime.and_then(|s| {
            std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(u64::from(s)))
        }),
        attributes: None,
        permissions: metadata.permissions.map(|p| p & 0o7777),
        uid: metadata.uid,
        gid: metadata.gid,
    };
    entry
}

impl Remote {
    fn attempt<T>(
        &self,
        check: &dyn Fn() -> io::Result<()>,
        run: impl FnOnce() -> io::Result<T>,
    ) -> ServerResult<T> {
        check()?;
        if self.elevated {
            return Ok(Err(ScanFailure::Elevated));
        }
        let result = run();
        check()?;
        match result {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => Err(error),
            other => Ok(other.map_err(|error| ScanFailure::from_error(&error))),
        }
    }
}

impl FileSource for Remote {
    fn is_elevated(&self) -> bool {
        self.elevated
    }

    fn transfer_endpoint(&self) -> Option<(&str, u16)> {
        Some((&self.connection.endpoint.0, self.connection.endpoint.1))
    }

    fn copy_from_session(
        &self,
        source: &dyn FileSource,
        from: &Path,
        to: &Path,
        advance: &mut dyn FnMut(u64) -> io::Result<()>,
    ) -> io::Result<bool> {
        let Some(source) = (source as &dyn std::any::Any).downcast_ref::<Remote>() else {
            return Ok(false);
        };
        self.server_copy(source, from, to, advance)
    }

    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        match self
            .runtime
            .block_on(self.sftp.symlink_metadata(wire(path)?))
        {
            Ok(meta) => Ok(Some(listed_entry(path.to_owned(), &meta))),
            Err(Error::Status(s)) if s.status_code == StatusCode::NoSuchFile => Ok(None),
            Err(error) => Err(sftp_error(error)),
        }
    }

    fn set_file_info(
        &self,
        path: &Path,
        info: &EntryMetadata,
        time: bool,
        attrs: bool,
    ) -> io::Result<()> {
        let mtime = info
            .modified
            .filter(|_| time)
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|t| u32::try_from(t.as_secs()).ok());
        let permissions = info.permissions.filter(|_| attrs).map(|p| p & 0o777);
        if mtime.is_none() && permissions.is_none() {
            return Ok(());
        }
        let path = wire(path)?;
        let atime = if mtime.is_some() {
            self.runtime
                .block_on(self.sftp.symlink_metadata(&path))
                .map_err(sftp_error)?
                .atime
                .or(mtime)
        } else {
            None
        };
        let attributes = FileAttributes {
            mtime,
            atime,
            permissions,
            ..Default::default()
        };
        self.runtime
            .block_on(self.sftp.raw.setstat(path, attributes))
            .map(|_| ())
            .map_err(sftp_error)
    }

    fn replace_file(&self, staged: &Path, target: &Path) -> io::Result<()> {
        if self.elevated {
            self.retain_owner(staged, target)?;
        }
        // SFTP v3 cannot atomically replace an existing name. Keep the previous
        // data under an exclusive sibling until the verified new file is live.
        let backup =
            target.with_file_name(format!(".itinavis-{:032x}.bak", rand::random::<u128>()));
        self.rename_new(target, &backup)
            .map_err(|e| io::Error::new(e.kind(), format!("{} · {e}", backup.display())))?;
        if let Err(error) = self.rename_new(staged, target) {
            if let Err(restore) = self.rename_new(&backup, target) {
                return Err(io::Error::other(format!(
                    "{error} · {} · {restore}",
                    backup.display()
                )));
            }
            return Err(error);
        }
        self.remove(&backup, Kind::File)
            .map_err(|e| io::Error::new(e.kind(), format!("{} · {e}", backup.display())))
    }

    fn is_remote(&self) -> bool {
        true
    }

    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.list_checked(folder, &|| Ok(()))
    }

    fn list_page_checked(
        &self,
        folder: &Path,
        token: Option<&str>,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Listing> {
        if token.is_some() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let entries = self
            .runtime
            .block_on(listing::read(&self.sftp.raw, folder, check))?;
        Ok(Listing {
            entries,
            next: None,
        })
    }

    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        // READDIR already classified links without following them.
        self.list(folder)
    }

    fn parallel_tree_reads(&self) -> bool {
        true
    }

    fn probe_du(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> ServerResult<FolderSummary> {
        self.attempt(check, || tree::summary(self, root, check))
    }

    fn probe_tree(
        &self,
        root: &Path,
        levels: Option<u32>,
        check: &dyn Fn() -> io::Result<()>,
        report: Option<&mut dyn FnMut(TreeUpdate)>,
    ) -> ServerResult<TreeListing> {
        self.attempt(check, || match report {
            Some(report) => tree::snapshot(self, root, levels, check, report),
            None => tree::snapshot(self, root, levels, check, &mut |_| {}),
        })
    }

    fn probe_text(
        &self,
        root: &Path,
        paths: &[PathBuf],
        text: &str,
        case: bool,
        check: &dyn Fn() -> io::Result<()>,
    ) -> ServerResult<TextMatches> {
        self.attempt(check, || search::run(self, root, paths, text, case, check))
    }

    fn du_summary(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<FolderSummary>> {
        Ok(self.probe_du(root, check)?.ok())
    }

    fn flat_tree(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<TreeListing>> {
        Ok(self.probe_tree(root, None, check, None)?.ok())
    }

    fn flat_tree_observed(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
        report: &mut dyn FnMut(TreeUpdate),
    ) -> io::Result<Option<TreeListing>> {
        Ok(self.probe_tree(root, None, check, Some(report))?.ok())
    }

    fn search_text(
        &self,
        root: &Path,
        paths: &[PathBuf],
        text: &str,
        case: bool,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<TextMatches>> {
        Ok(self.probe_text(root, paths, text, case, check)?.ok())
    }

    fn is_link(&self, path: &Path) -> io::Result<bool> {
        let meta = self
            .runtime
            .block_on(self.sftp.symlink_metadata(wire(path)?))
            .map_err(sftp_error)?;
        match meta.file_type() {
            FileType::Dir | FileType::File => Ok(false),
            FileType::Symlink => Ok(true),
            FileType::Other => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        self.runtime
            .block_on(self.sftp.raw.mkdir(wire(path)?, FileAttributes::empty()))
            .map(|_| ())
            .map_err(sftp_error)
    }

    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        let from = wire(from)?;
        let target = self.new_target(to)?;
        // Standard v3 RENAME must also reject a target created after the LSTAT.
        self.runtime
            .block_on(self.sftp.raw.rename(from, target))
            .map(|_| ())
            .map_err(sftp_error)
    }

    fn remove(&self, path: &Path, kind: Kind) -> io::Result<()> {
        let path = wire(path)?;
        match kind {
            Kind::Folder => self.runtime.block_on(self.sftp.raw.rmdir(path)),
            Kind::File => self.runtime.block_on(self.sftp.raw.remove(path)),
            Kind::Other => return Err(io::ErrorKind::Unsupported.into()),
        }
        .map(|_| ())
        .map_err(sftp_error)
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        self.sftp.reader(self.runtime.clone(), wire(path)?)
    }

    fn write_new(&self, path: &Path, input: &mut dyn Read) -> io::Result<()> {
        let target = self.new_target(path)?;
        let temp =
            wire(&path.with_file_name(format!(".itinavis-{:032x}.part", rand::random::<u128>())))?;
        self.sftp.upload(&self.runtime, &temp, input)?;
        // Standard v3 RENAME must reject an existing destination.
        let result = self
            .runtime
            .block_on(self.sftp.raw.rename(&temp, target))
            .map(|_| ())
            .map_err(sftp_error);
        if result.is_err() {
            let _ = self.runtime.block_on(self.sftp.raw.remove(temp));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_classifies_sftp_failures_and_preserves_server_diagnostics() {
        use io::ErrorKind;
        for (status_code, kind) in [
            (StatusCode::NoSuchFile, ErrorKind::NotFound),
            (StatusCode::PermissionDenied, ErrorKind::PermissionDenied),
            (StatusCode::Failure, ErrorKind::Other),
            (StatusCode::Eof, ErrorKind::UnexpectedEof),
            (StatusCode::BadMessage, ErrorKind::InvalidData),
            (StatusCode::NoConnection, ErrorKind::NotConnected),
            (StatusCode::ConnectionLost, ErrorKind::ConnectionReset),
            (StatusCode::OpUnsupported, ErrorKind::Unsupported),
        ] {
            let err = sftp_error(Error::Status(russh_sftp::protocol::Status {
                id: 8,
                status_code,
                error_message: "server diagnostic".into(),
                language_tag: "en".into(),
            }));
            assert_eq!(err.kind(), kind);
            assert!(err.to_string().contains("server diagnostic"));
        }
        assert_eq!(sftp_error(Error::Timeout).kind(), ErrorKind::TimedOut);
    }

    #[test]
    fn readdir_fields_keep_root_ids_epoch_and_absent_values_distinct() {
        let mut attrs = FileAttributes {
            permissions: Some(0o100640),
            uid: Some(0),
            gid: Some(100),
            mtime: Some(0),
            size: Some(0),
            ..Default::default()
        };
        let entry = listed_entry("/файл".into(), &attrs);
        assert_eq!(entry.kind, Kind::File);
        assert_eq!(entry.size, Some(0));
        assert_eq!(entry.metadata.modified, Some(std::time::UNIX_EPOCH));
        assert_eq!(entry.metadata.permissions, Some(0o640));
        assert_eq!(entry.metadata.uid, Some(0));
        assert_eq!(entry.metadata.gid, Some(100));
        attrs.size = None;
        attrs.mtime = None;
        let entry = listed_entry("/missing".into(), &attrs);
        assert_eq!(entry.size, None);
        assert_eq!(entry.metadata.modified, None);
    }

    #[test]
    fn remote_paths_keep_login_root_and_reject_traversal() {
        let folder = login_path("/home/user".into()).unwrap();
        assert_eq!(
            wire(&child(&folder, "a b").unwrap()).unwrap(),
            "/home/user/a b"
        );
        for name in ["", ".", "..", "a/b", "/absolute", "a\\b", "foo\0"] {
            assert!(child(&folder, name).is_err());
        }
        for path in ["relative", "//server/path", "/a/../b", "/a\\b"] {
            assert!(login_path(path.into()).is_err());
        }
    }
}
