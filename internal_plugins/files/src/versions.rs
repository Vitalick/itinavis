//! Optional object history and read-only snapshots for the transfer engine.
use crate::{Entry, FileSource, Kind, Location, Publication};
use std::io::{self, ErrorKind, Read};
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Revision {
    pub id: String,
    pub etag: String,
    pub current: bool,
    /// None denotes a delete marker. Zero bytes is an ordinary empty object.
    pub size: Option<u64>,
    #[serde(with = "crate::file_time")]
    pub modified: Option<SystemTime>,
    pub storage_class: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct History {
    pub entries: Vec<Revision>,
    pub next: Option<String>,
}

pub trait VersionStore: Send + Sync {
    fn history(&self, path: &Path, cursor: Option<&str>) -> io::Result<History>;
    fn read_revision(
        &self,
        path: &Path,
        selected: &Revision,
        limit: Option<u64>,
    ) -> io::Result<Box<dyn Read + Send>>;
    fn properties(&self, path: &Path, selected: &Revision) -> io::Result<Vec<(String, String)>>;
    fn tags(&self, path: &Path, selected: &Revision) -> io::Result<Vec<(String, String)>>;
    /// Create a new latest revision only when the reviewed current revision
    /// still matches. Neither the source nor any previous revision is removed.
    fn restore(&self, path: &Path, selected: &Revision, current: &Revision) -> io::Result<()>;
}

impl Location {
    pub fn version_store(&self) -> io::Result<&dyn VersionStore> {
        self.source
            .versions()
            .ok_or_else(|| ErrorKind::Unsupported.into())
    }

    /// Keep a particular version pinned throughout a queued export, even if
    /// another tab changes the current version or switches folders.
    pub fn snapshot(&self, revision: &Revision) -> io::Result<(Self, Entry)> {
        self.version_store()?;
        let size = revision.size.ok_or(ErrorKind::NotFound)?;
        let parent = self
            .path
            .parent()
            .ok_or(ErrorKind::InvalidInput)?
            .to_owned();
        let mut item = Entry::posix(self.path.clone(), Kind::File, Some(size));
        item.metadata.modified = revision.modified;
        let snapshot = Snapshot {
            original: self.clone(),
            revision: revision.clone(),
            item: item.clone(),
        };
        Ok((
            Location {
                path: parent,
                source: Arc::new(snapshot),
            },
            item,
        ))
    }
}

struct Snapshot {
    original: Location,
    revision: Revision,
    item: Entry,
}

impl FileSource for Snapshot {
    fn virtual_directories(&self) -> bool {
        true
    }

    fn publication(&self) -> Publication {
        Publication::ReadOnly
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn is_elevated(&self) -> bool {
        self.original.source.is_elevated()
    }
    fn is_link(&self, _: &Path) -> io::Result<bool> {
        Ok(false)
    }
    fn transfer_endpoint(&self) -> Option<(&str, u16)> {
        self.original.source.transfer_endpoint()
    }
    fn storage_path(&self, path: &Path) -> std::path::PathBuf {
        self.original.source.storage_path(path)
    }
    fn transfer_name(&self, path: &Path) -> io::Result<std::ffi::OsString> {
        self.original.source.transfer_name(path)
    }
    fn display_path(&self, path: &Path) -> String {
        format!(
            "{} · {}",
            self.original.source.display_path(path),
            self.revision.id
        )
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        if self.original.path.parent() != Some(folder) {
            return Err(ErrorKind::NotFound.into());
        }
        Ok(vec![self.item.clone()])
    }
    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        if self.original.path.parent() == Some(path) {
            return Ok(Some(Entry::posix(path.into(), Kind::Folder, None)));
        }
        Ok((path == self.original.path).then(|| self.item.clone()))
    }
    fn open(&self, file: &Path) -> io::Result<Box<dyn Read + Send>> {
        if file != self.original.path {
            return Err(ErrorKind::NotFound.into());
        }
        self.original
            .version_store()?
            .read_revision(file, &self.revision, None)
    }
}
