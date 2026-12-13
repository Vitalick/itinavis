//! File sources supply directory entries and readable content to independent features.
pub mod drives;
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
    /// Hidden by the source's native convention, independently of readability.
    pub hidden: bool,
    /// The Windows system attribute, independent of the hidden bit.
    pub system: bool,
}

impl Entry {
    /// Unix-style entries, including SFTP listings on Windows.
    pub fn posix(path: PathBuf, kind: Kind, size: Option<u64>) -> Self {
        let hidden = path
            .file_name()
            .is_some_and(|s| s.as_encoded_bytes().starts_with(b"."));
        Self {
            path,
            kind,
            size,
            hidden,
            system: false,
        }
    }

    /// Attach local visibility attributes to a path supplied by a disk scanner.
    pub fn from_scan(path: PathBuf, kind: Kind, size: u64) -> Self {
        #[cfg(not(windows))]
        {
            Self::posix(path, kind, Some(size))
        }
        #[cfg(windows)]
        {
            let metadata = fs::symlink_metadata(&path).ok();
            Self::windows(path, kind, Some(size), metadata)
        }
    }

    fn local(item: &fs::DirEntry, meta: Option<&fs::Metadata>, kind: Kind) -> Self {
        let size = meta.filter(|_| kind == Kind::File).map(fs::Metadata::len);
        #[cfg(not(windows))]
        {
            Self::posix(item.path(), kind, size)
        }
        #[cfg(windows)]
        {
            // Read the listing's attributes even for a broken link or an inaccessible target.
            Self::windows(item.path(), kind, size, item.metadata().ok())
        }
    }

    #[cfg(windows)]
    fn windows(path: PathBuf, kind: Kind, size: Option<u64>, meta: Option<fs::Metadata>) -> Self {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
        };
        let attrs = meta.map_or(0, |m| m.file_attributes());
        Self {
            path,
            kind,
            size,
            hidden: attrs & FILE_ATTRIBUTE_HIDDEN != 0,
            system: attrs & FILE_ATTRIBUTE_SYSTEM != 0,
        }
    }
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
                    return Ok(Entry::local(&item, None, Kind::Other));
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
                Ok(Entry::local(&item, Some(&meta), kind))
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
            let item = item?;
            // Follow links for navigation, but keep broken or inaccessible entries visible.
            let meta = fs::metadata(item.path()).ok();
            let kind = match &meta {
                Some(m) if m.is_dir() => Kind::Folder,
                Some(m) if m.is_file() => Kind::File,
                _ => Kind::Other,
            };
            entries.push(Entry::local(&item, meta.as_ref(), kind));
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

    #[cfg(windows)]
    #[test]
    fn windows_visibility_follows_hidden_and_system_independently_of_names() {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, SetFileAttributesW,
        };
        let temp = tempfile::tempdir().unwrap();
        let cases = [
            (".visible", false, false),
            ("hidden", true, false),
            ("system", false, true),
            ("both", true, true),
        ];
        for (name, hidden, system) in cases {
            let path = temp.path().join(name);
            fs::create_dir(&path).unwrap();
            if hidden || system {
                let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
                let flags = (u32::from(hidden) * FILE_ATTRIBUTE_HIDDEN)
                    | (u32::from(system) * FILE_ATTRIBUTE_SYSTEM);
                // SAFETY: path is a live NUL-terminated UTF-16 buffer for this call.
                assert_ne!(unsafe { SetFileAttributesW(path.as_ptr(), flags) }, 0);
            }
        }
        for items in [
            LocalFiles.list(temp.path()),
            LocalFiles.list_tree(temp.path()),
        ] {
            let items = items.unwrap();
            for (name, hidden, system) in cases {
                let entry = items.iter().find(|e| e.path.ends_with(name)).unwrap();
                assert_eq!(entry.kind, Kind::Folder);
                assert_eq!((entry.hidden, entry.system), (hidden, system), "{name}");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_visibility_uses_only_the_basename() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join(".private");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("plain.txt"), []).unwrap();
        assert!(LocalFiles.list(temp.path()).unwrap()[0].hidden);
        let item = &LocalFiles.list(&folder).unwrap()[0];
        assert!(!item.hidden && !item.system);
    }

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
