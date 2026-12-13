use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use itinavis_files::{Entry, FileSource, Kind};
use russh_sftp::{
    client::{SftpSession, error::Error, fs::File},
    protocol::{FileAttributes, FileType, OpenFlags, StatusCode},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    runtime::Runtime,
};

pub(super) struct Remote {
    pub sftp: SftpSession,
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
    fn new_target(&self, path: &Path) -> io::Result<String> {
        let target = wire(path)?;
        match self.runtime.block_on(self.sftp.symlink_metadata(&target)) {
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(Error::Status(s)) if s.status_code == StatusCode::NoSuchFile => Ok(target),
            Err(error) => Err(error.into()),
        }
    }
}

impl FileSource for Remote {
    fn is_remote(&self) -> bool {
        true
    }

    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for item in self.runtime.block_on(self.sftp.read_dir(wire(folder)?))? {
            let path = child(folder, &item.file_name())?;
            let (kind, size) = match item.file_type() {
                FileType::Dir => (Kind::Folder, None),
                FileType::File => (Kind::File, item.metadata().size),
                FileType::Symlink | FileType::Other => (Kind::Other, None),
            };
            entries.push(Entry::posix(path, kind, size));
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
            .block_on(self.sftp.symlink_metadata(wire(path)?))?;
        match meta.file_type() {
            FileType::Dir | FileType::File => Ok(false),
            FileType::Symlink => Ok(true),
            FileType::Other => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        Ok(self.runtime.block_on(self.sftp.create_dir(wire(path)?))?)
    }

    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        let from = wire(from)?;
        let target = self.new_target(to)?;
        // Standard v3 RENAME must also reject a target created after the LSTAT.
        Ok(self.runtime.block_on(self.sftp.rename(from, target))?)
    }

    fn remove(&self, path: &Path, kind: Kind) -> io::Result<()> {
        let path = wire(path)?;
        match kind {
            Kind::Folder => self.runtime.block_on(self.sftp.remove_dir(path))?,
            Kind::File => self.runtime.block_on(self.sftp.remove_file(path))?,
            Kind::Other => return Err(io::ErrorKind::Unsupported.into()),
        }
        Ok(())
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(io::BufReader::with_capacity(
            64 * 1024,
            Stream {
                file: self.runtime.block_on(self.sftp.open(wire(path)?))?,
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
            file: self.runtime.block_on(
                self.sftp
                    .open_with_flags_and_attributes(&temp, flags, attrs),
            )?,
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
                .map_err(Into::into)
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
