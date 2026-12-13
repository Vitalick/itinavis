use super::SyncOptions;
use itinavis_files::{CopyProgress, Entry, Kind, Location, child_path, transfer::Options};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub(super) fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

#[derive(Serialize, PartialEq, Eq)]
pub(super) struct Record {
    pub folder: bool,
    pub size: Option<u64>,
    pub modified_ns: Option<i128>,
    pub id: Option<u128>,
    pub sha256: Option<String>,
    permissions: Option<u32>,
    attrs: Option<u32>,
    hidden: bool,
    system: bool,
}

impl Record {
    fn read(
        root: &Location,
        entry: &Entry,
        checksum: bool,
        progress: &CopyProgress,
    ) -> io::Result<Self> {
        let id = root.source.transfer_id(&entry.path)?;
        let folder = entry.kind == Kind::Folder;
        let sha256 = if checksum && !folder {
            let mut reader = root.source.open_checked(&entry.path, id)?;
            let mut buf = vec![0; 64 * 1024];
            let mut size = 0u64;
            let mut hasher = Sha256::new();
            loop {
                progress.checkpoint()?;
                let read = reader.read(&mut buf)?;
                if read == 0 {
                    break;
                }
                size += read as u64;
                hasher.update(&buf[..read]);
            }
            if entry.size.is_some_and(|n| n != size) {
                return Err(invalid("size changed during comparison"));
            }
            let current = root
                .source
                .transfer_info(&entry.path)?
                .ok_or(io::ErrorKind::NotFound)?;
            if root.source.transfer_id(&entry.path)? != id
                || current.kind != entry.kind
                || current.metadata != entry.metadata
                || current.size != entry.size
            {
                return Err(invalid("file changed during comparison"));
            }
            Some(format!("{:x}", hasher.finalize()))
        } else {
            None
        };
        let metadata = entry.metadata;
        let modified_ns =
            metadata
                .modified
                .filter(|_| !folder)
                .map(|t| match t.duration_since(UNIX_EPOCH) {
                    Ok(delta) => delta.as_nanos() as i128,
                    Err(error) => -(error.duration().as_nanos() as i128),
                });
        Ok(Self {
            folder,
            size: entry.size,
            modified_ns,
            id,
            sha256,
            permissions: metadata.permissions,
            attrs: metadata.attributes,
            hidden: entry.hidden,
            system: entry.system,
        })
    }
}

#[derive(Serialize)]
pub(super) struct Tree {
    root_id: Option<u128>,
    pub entries: BTreeMap<PathBuf, Record>,
}

impl Tree {
    pub fn read(
        root: &Location,
        options: &SyncOptions,
        masks: &Options,
        blocked: &mut BTreeSet<PathBuf>,
        progress: &CopyProgress,
    ) -> io::Result<Self> {
        if root
            .path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(invalid("relative parent in sync root"));
        }
        check_root(root)?;
        let root_id = root.source.transfer_id(&root.path)?;
        let mut entries = BTreeMap::new();
        let mut folders = vec![(root.path.clone(), PathBuf::new(), 0usize)];
        while let Some((folder, logical, level)) = folders.pop() {
            progress.checkpoint()?;
            if !folder.starts_with(&root.path) {
                return Err(invalid("listing outside its root"));
            }
            if options.depth.is_some_and(|depth| level >= depth) {
                blocked.insert(logical);
                continue;
            }
            let mut names = BTreeSet::new();
            for entry in root.source.list_tree(&folder)? {
                progress.checkpoint()?;
                let name = root.source.transfer_name(&entry.path)?;
                let path = child_path(&logical, &name)?;
                if path.to_str().is_none() {
                    return Err(invalid("non-UTF-8 path in comparison"));
                }
                if root.source.child(&folder, &name)?.as_os_str() != entry.path.as_os_str()
                    || !names.insert(name)
                {
                    return Err(invalid("unexpected or duplicate listing entry"));
                }
                let mut logical_entry = entry.clone();
                logical_entry.path = path.clone();
                if !masks.matches(&logical_entry)
                    || options.omit.contains(&path)
                    || (!options.include_hidden && (entry.hidden || entry.system))
                {
                    blocked.insert(path);
                    continue;
                }
                if entry.kind == Kind::Other {
                    return Err(invalid("symlink or unsupported entry in comparison"));
                }
                let folder_entry = entry.kind == Kind::Folder;
                if folder_entry {
                    if root.source.is_link(&entry.path)? {
                        return Err(invalid("symlink in comparison"));
                    }
                    folders.push((entry.path.clone(), path.clone(), level + 1));
                }
                // Windows directory enumeration can return a cached timestamp.
                // Use the same no-follow metadata as the transfer engine.
                let entry = if root.source.is_remote() {
                    entry
                } else {
                    let fresh = root
                        .source
                        .transfer_info(&entry.path)?
                        .ok_or(io::ErrorKind::NotFound)?;
                    if fresh.kind != entry.kind || fresh.size != entry.size {
                        return Err(invalid("listing changed during comparison"));
                    }
                    fresh
                };
                let record = Record::read(root, &entry, options.checksum, progress)?;
                if entries.insert(path, record).is_some() {
                    return Err(invalid("ambiguous listing"));
                }
            }
        }
        Ok(Self { root_id, entries })
    }

    pub fn check_parents(
        &self,
        root: &Location,
        relative: &Path,
        created: &BTreeMap<PathBuf, Option<u128>>,
    ) -> io::Result<()> {
        check_root(root)?;
        if root.source.transfer_id(&root.path)? != self.root_id {
            return Err(invalid("sync root changed"));
        }
        let mut parent = PathBuf::new();
        for part in relative
            .parent()
            .ok_or(io::ErrorKind::InvalidInput)?
            .components()
        {
            parent.push(part);
            let path = project(root, &parent)?;
            let expected = self
                .entries
                .get(&parent)
                .map(|s| s.id)
                .or_else(|| created.get(&parent).copied());
            let Some(expected) = expected else {
                if root.source.transfer_info(&path)?.is_none() {
                    // The entire branch was absent on the opposite side.
                    return Ok(());
                }
                return Err(invalid("an unplanned directory appeared"));
            };
            if root.source.is_link(&path)?
                || root.source.transfer_id(&path)? != expected
                || root
                    .source
                    .transfer_info(&path)?
                    .is_none_or(|e| e.kind != Kind::Folder)
            {
                return Err(invalid("parent directory changed since comparison"));
            }
        }
        Ok(())
    }

    pub fn check_item(
        &self,
        root: &Location,
        relative: &Path,
        progress: &CopyProgress,
    ) -> io::Result<Option<Entry>> {
        let path = project(root, relative)?;
        let fresh = root.source.transfer_info(&path)?;
        match (&fresh, self.entries.get(relative)) {
            (None, None) => return Ok(None),
            // An unmarked object prefix ceases to exist with its last child.
            (None, Some(old))
                if old.folder && old.id.is_none() && root.source.virtual_directories() =>
            {
                return Ok(None);
            }
            (Some(current), Some(previous))
                if current.kind != Kind::Other && !root.source.is_link(&path)? =>
            {
                let record = Record::read(root, current, previous.sha256.is_some(), progress)?;
                if &record == previous {
                    return Ok(fresh);
                }
            }
            _ => {}
        }
        Err(invalid("item changed since comparison"))
    }
}

fn check_root(root: &Location) -> io::Result<()> {
    if root.source.is_link(&root.path)? {
        return Err(invalid("refusing a symlink root"));
    }
    if root.path.parent().is_some()
        && root
            .source
            .transfer_info(&root.path)?
            .is_none_or(|e| e.kind != Kind::Folder)
    {
        return Err(invalid("expected a directory root"));
    }
    Ok(())
}

pub(super) fn project(root: &Location, path: &Path) -> io::Result<PathBuf> {
    path.iter().try_fold(root.path.clone(), |parent, name| {
        root.source.child(&parent, name)
    })
}
