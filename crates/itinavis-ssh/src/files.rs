use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use itinavis_files::{Entry, EntryMetadata, FileSource, Kind};
use itinavis_plugins::{Plugin, dispatch};
use russh_sftp::{
    client::{SftpSession, error::Error, fs::File},
    protocol::{FileAttributes, FileType, OpenFlags, StatusCode},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    runtime::Runtime,
};
#[path = "../../../sdk/native/sftp.rs"]
mod abi;
mod copy;
mod sudo;
pub(super) use sudo::sudo_challenge;
pub use sudo::{SudoAccess, SudoPassword};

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
    pub sftp: SftpSession,
    pub runtime: Arc<Runtime>,
}

// Only known system executables are eligible. No path, command, credential
// or other data from a server profile is interpolated into the request.
const SUDO_MARKER: &[u8] = b"ITINAVIS-SFTP";

fn sudo_command(token: Option<&str>) -> String {
    let options = match token {
        Some(token) => format!("-k -S -p {token}"),
        None => "-n".to_owned(),
    };
    format!(
        r#"/bin/sh -c '
for server in /usr/lib/openssh/sftp-server /usr/libexec/openssh/sftp-server /usr/lib/ssh/sftp-server /usr/libexec/sftp-server; do
    if [ -x "$server" ]; then
        printf ITINAVIS-SFTP
        exec /usr/bin/sudo {options} -u root -- "$server"
    fi
done
exit 127'"#
    )
}

pub(super) async fn sudo_sftp(
    mut channel: super::ChannelHandle,
) -> Result<SftpSession, super::ConnectError> {
    channel.exec(true, sudo_command(None).as_bytes()).await?;
    super::accepted(&mut channel, "sudo SFTP").await?;
    let mut stream = channel.into_stream();
    // A forced internal-sftp command can silently ignore exec. In that case
    // the server must not get an elevated badge for an ordinary session.
    let mut prefix = [0; SUDO_MARKER.len()];
    stream.read_exact(&mut prefix).await?;
    if prefix != SUDO_MARKER {
        return Err(super::ConnectError::SudoUnavailable);
    }
    Ok(SftpSession::new(stream).await?)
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
            .block_on(self.sftp.set_metadata(path, attributes))
            .map_err(sftp_error)
    }

    fn replace_file(&self, staged: &Path, target: &Path) -> io::Result<()> {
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
        let mut entries = Vec::new();
        for item in self
            .runtime
            .block_on(self.sftp.read_dir(wire(folder)?))
            .map_err(sftp_error)?
        {
            let path = child(folder, &item.file_name())?;
            entries.push(listed_entry(path, &item.metadata()));
        }
        entries.sort_by_cached_key(|e| {
            (
                e.kind,
                e.path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
        });
        Ok(entries)
    }

    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        // READDIR already classified links without following them.
        self.list(folder)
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
            .block_on(self.sftp.create_dir(wire(path)?))
            .map_err(sftp_error)
    }

    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        let from = wire(from)?;
        let target = self.new_target(to)?;
        // Standard v3 RENAME must also reject a target created after the LSTAT.
        self.runtime
            .block_on(self.sftp.rename(from, target))
            .map_err(sftp_error)
    }

    fn remove(&self, path: &Path, kind: Kind) -> io::Result<()> {
        let path = wire(path)?;
        match kind {
            Kind::Folder => self.runtime.block_on(self.sftp.remove_dir(path)),
            Kind::File => self.runtime.block_on(self.sftp.remove_file(path)),
            Kind::Other => return Err(io::ErrorKind::Unsupported.into()),
        }
        .map_err(sftp_error)
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(io::BufReader::with_capacity(
            64 * 1024,
            Stream {
                file: self
                    .runtime
                    .block_on(self.sftp.open(wire(path)?))
                    .map_err(sftp_error)?,
                runtime: self.runtime.clone(),
            },
        )))
    }

    fn write_new(&self, path: &Path, input: &mut dyn Read) -> io::Result<()> {
        let target = self.new_target(path)?;
        let temp =
            wire(&path.with_file_name(format!(".itinavis-{:032x}.part", rand::random::<u128>())))?;
        let flags = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
        let attrs = FileAttributes {
            permissions: Some(0o600),
            ..Default::default()
        };
        let mut output = Stream {
            file: self
                .runtime
                .block_on(
                    self.sftp
                        .open_with_flags_and_attributes(&temp, flags, attrs),
                )
                .map_err(sftp_error)?,
            runtime: self.runtime.clone(),
        };
        // Keep the synchronous source outside block_on: it may be a stream from
        // this or a second SFTP session. Wait for write acknowledgements on close.
        let written = {
            let mut buffered = io::BufWriter::with_capacity(64 * 1024, &mut output);
            io::copy(input, &mut buffered).and_then(|_| buffered.flush())
        };
        let closed = self.runtime.block_on(output.file.close());
        let result = written.and(closed).and_then(|()| {
            // SFTP v3 RENAME must reject an existing destination. Never request
            // the POSIX rename extension, which would replace the target.
            self.runtime
                .block_on(self.sftp.rename(&temp, &target))
                .map_err(sftp_error)
        });
        if result.is_err() {
            let _ = self.runtime.block_on(self.sftp.remove_file(temp));
        }
        result
    }
}

struct Stream {
    file: File,
    runtime: Arc<Runtime>,
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.runtime.block_on(self.file.read(buf))
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.runtime.block_on(self.file.write(buf))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.runtime.block_on(self.file.flush())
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
