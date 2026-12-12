//! File sources supply directory entries and readable content to independent features.
mod transfer;
use std::{
    ffi::OsStr,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
pub use transfer::{CopyProgress, child_path, copy_items};

pub trait FileSource: Send + Sync {
    fn is_remote(&self) -> bool {
        false
    }
    fn is_link(&self, _path: &Path) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn create_dir(&self, _path: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// Rename an entry without replacing any existing target.
    fn rename_new(&self, _from: &Path, _to: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn remove(&self, _path: &Path, _kind: Kind) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>>;
    /// Return immediate children without following links during recursive operations.
    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        let mut entries = self.list(folder)?;
        for item in &mut entries {
            if self.is_link(&item.path)? {
                item.kind = Kind::Other;
                item.size = None;
            }
        }
        Ok(entries)
    }
    fn open(&self, file: &Path) -> io::Result<Box<dyn Read + Send>>;

    /// Publish a new file only after reading the complete input.
    fn write_new(&self, _file: &Path, _input: &mut dyn Read) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[derive(Clone)]
pub struct Location {
    pub source: Arc<dyn FileSource>,
    pub path: PathBuf,
}

impl Location {
    pub fn at(&self, path: PathBuf) -> Self {
        Self {
            source: self.source.clone(),
            path,
        }
    }

    pub fn copy_into(&self, folder: &Location) -> io::Result<()> {
        let name = self.path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let mut input = self.source.open(&self.path)?;
        folder
            .source
            .write_new(&child_path(&folder.path, name)?, &mut input)
    }

    /// Rename this entry in its current directory and return the new path.
    ///
    /// # Errors
    /// Rejects invalid names, occupied targets and unsupported or failed renames.
    pub fn rename(&self, new_name: &OsStr) -> io::Result<PathBuf> {
        let parent = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let target = child_path(parent, new_name)?;
        self.source.rename_new(&self.path, &target)?;
        Ok(target)
    }
}

#[derive(Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: Kind,
    pub size: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Folder,
    File,
    Other,
}

pub struct LocalFiles;

impl FileSource for LocalFiles {
    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        fs::read_dir(folder)?
            .map(|item| {
                let item = item?;
                let Ok(meta) = item.metadata() else {
                    return Ok(Entry {
                        path: item.path(),
                        kind: Kind::Other,
                        size: None,
                    });
                };
                #[cfg(windows)]
                let link = {
                    use std::os::windows::fs::MetadataExt;
                    meta.file_attributes() & 0x400 != 0
                };
                #[cfg(not(windows))]
                let link = meta.is_symlink();
                let kind = if link {
                    Kind::Other
                } else if meta.is_file() {
                    Kind::File
                } else if meta.is_dir() {
                    Kind::Folder
                } else {
                    Kind::Other
                };
                Ok(Entry {
                    path: item.path(),
                    kind,
                    size: (kind == Kind::File).then_some(meta.len()),
                })
            })
            .collect()
    }
    fn is_link(&self, path: &Path) -> io::Result<bool> {
        let meta = fs::symlink_metadata(path)?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            // Directory junctions and other reparse points can also create cycles.
            Ok(meta.file_attributes() & 0x400 != 0)
        }
        #[cfg(not(windows))]
        Ok(meta.is_symlink())
    }
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        fs::create_dir(path)
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(Into::into)
    }
    #[cfg(windows)]
    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

        let parent = from.parent().ok_or(io::ErrorKind::InvalidInput)?;
        if to.parent() != Some(parent) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // Get an extended-length path without following the entry or normalizing its name.
        let folder = fs::canonicalize(parent.join("."))?;
        let wide = |path: &Path| -> io::Result<Vec<u16>> {
            let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
            let path = child_path(&folder, name)?;
            Ok(path.as_os_str().encode_wide().chain([0]).collect())
        };

        let from = wide(from)?;
        let to = wide(to)?;
        // SAFETY: both UTF-16 buffers are NUL-terminated and live throughout the call.
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn remove(&self, path: &Path, kind: Kind) -> io::Result<()> {
        match kind {
            Kind::Folder => fs::remove_dir(path),
            Kind::File => fs::remove_file(path),
            Kind::Other => Err(io::ErrorKind::Unsupported.into()),
        }
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for item in fs::read_dir(folder)? {
            let path = item?.path();
            // Follow links for navigation, but keep broken or inaccessible entries visible.
            let meta = fs::metadata(&path).ok();
            let kind = match &meta {
                Some(m) if m.is_dir() => Kind::Folder,
                Some(m) if m.is_file() => Kind::File,
                _ => Kind::Other,
            };
            entries.push(Entry {
                path,
                kind,
                size: meta.filter(|m| m.is_file()).map(|m| m.len()),
            });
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

    fn open(&self, file: &Path) -> io::Result<Box<dyn Read + Send>> {
        if !fs::metadata(file)?.is_file() {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        Ok(Box::new(fs::File::open(file)?))
    }

    fn write_new(&self, file: &Path, input: &mut dyn Read) -> io::Result<()> {
        if file.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let parent = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        io::copy(input, temporary.as_file_mut())?;
        temporary.persist_noclobber(file)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_stays_in_the_folder_and_preserves_existing_entries() {
        let root = tempfile::tempdir().unwrap();
        let file = Location {
            source: Arc::new(LocalFiles),
            path: root.path().join("old"),
        };
        fs::write(&file.path, b"source").unwrap();
        let occupied = root.path().join("taken");
        fs::write(&occupied, b"keep").unwrap();
        for invalid in ["", "..", "../escape", "a/b", "bad\0name"] {
            assert_eq!(
                file.rename(invalid.as_ref()).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        #[cfg(windows)]
        assert_eq!(
            file.at(root.path().join("old."))
                .rename("alias".as_ref())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            file.rename("taken".as_ref()).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&occupied).unwrap(), b"keep");
        let renamed = file.rename("новое имя".as_ref()).unwrap();
        assert_eq!(renamed, root.path().join("новое имя"));
        assert_eq!(fs::read(renamed).unwrap(), b"source");
        assert!(!file.path.exists());
    }

    #[test]
    fn rename_keeps_directory_contents_and_supports_long_paths() {
        let root = tempfile::tempdir().unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: root
                .path()
                .join("long-name".repeat(17))
                .join("part".repeat(32))
                .join("old"),
        };
        fs::create_dir_all(&folder.path).unwrap();
        fs::write(folder.path.join("child"), b"keep").unwrap();
        let renamed = folder.rename("new".as_ref()).unwrap();
        assert_eq!(fs::read(renamed.join("child")).unwrap(), b"keep");
        assert!(!folder.path.exists());
    }

    #[test]
    fn copy_preserves_an_existing_destination() {
        let destination = tempfile::tempdir().unwrap();
        let source = Location {
            source: Arc::new(LocalFiles),
            path: Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
        };
        let folder = source.at(destination.path().into());
        source.copy_into(&folder).unwrap();
        let target = folder.path.join("Cargo.toml");
        assert_eq!(fs::read(&source.path).unwrap(), fs::read(&target).unwrap());
        fs::write(&target, "keep").unwrap();
        assert_eq!(
            source.copy_into(&folder).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(target).unwrap(), b"keep");
    }
    #[test]
    fn local_entries_can_be_opened_through_the_source() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let entries = LocalFiles.list(folder).unwrap();
        assert!(entries[0].kind == Kind::Folder);
        let manifest = entries
            .iter()
            .find(|e| e.path.ends_with("Cargo.toml"))
            .unwrap();
        let mut content = String::new();
        LocalFiles
            .open(&manifest.path)
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert!(content.contains("[package]"));
        assert_eq!(manifest.size, Some(content.len() as u64));
    }
}
