//! Ordered bookmarks scoped to the local computer or a saved SFTP identity.

use crate::{read_json, write_json};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    io,
    path::Path,
};

/// An owner includes the remote endpoint so a reused profile name cannot redirect bookmarks.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Owner {
    /// Local bookmarks are shared by all local panes.
    Local,
    /// An object store or externally configured filesystem and its exact access scope.
    Storage {
        id: u64,
        address: String,
        identity: String,
    },
    /// Name-based identity from the original profile format.
    Sftp {
        /// Name of the selected connection profile.
        profile: String,
        /// Server name or address.
        host: String,
        /// SSH port.
        port: u16,
        /// Login name.
        user: String,
    },
    /// A stable profile id plus its endpoint. Renames retain access, account changes do not.
    Server {
        id: u64,
        host: String,
        port: u16,
        user: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    owner: Owner,
    paths: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    labels: BTreeMap<String, Labels>,
}

/// A shortcut and its optional presentation. Only the path is ever opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bookmark {
    pub path: String,
    pub name: String,
    pub group: String,
}

impl Bookmark {
    pub fn new(path: String) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }

    pub fn valid_labels(&self) -> bool {
        valid_label(&self.name) && valid_label(&self.group)
    }
}

fn valid_label(text: &str) -> bool {
    text.len() <= 512 && text.trim() == text && !text.contains(char::is_control)
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Labels {
    name: String,
    group: String,
}

impl Group {
    fn bookmarks(&self) -> Vec<Bookmark> {
        self.paths
            .iter()
            .map(|path| {
                let mut item = Bookmark::new(path.clone());
                if let Some(labels) = self.labels.get(path) {
                    item.name.clone_from(&labels.name);
                    item.group.clone_from(&labels.group);
                }
                item
            })
            .collect()
    }
}

impl Owner {
    fn accepts(&self, paths: &[String]) -> bool {
        if let Self::Storage {
            id,
            address,
            identity,
        } = self
            && (*id == 0 || address.is_empty() || identity.is_empty())
        {
            return false;
        }
        if let Self::Server {
            id,
            host,
            user,
            port,
        } = self
            && (*id == 0
                || *port == 0
                || [host, user]
                    .iter()
                    .any(|value| value.trim().is_empty() || value.contains(char::is_control)))
        {
            return false;
        }
        if let Self::Sftp {
            profile,
            host,
            port,
            user,
        } = self
            && (*port == 0
                || [profile, host, user]
                    .iter()
                    .any(|value| value.trim().is_empty() || value.contains(char::is_control)))
        {
            return false;
        }
        let mut seen = HashSet::with_capacity(paths.len());
        paths.iter().all(|path| {
            seen.insert(path)
                && !path.contains('\0')
                && match self {
                    Self::Local => Path::new(path).is_absolute(),
                    // SFTP paths use POSIX separators even on Windows, just like the wire format.
                    Self::Sftp { .. } | Self::Server { .. } | Self::Storage { .. } => {
                        path.starts_with('/')
                            && !path.starts_with("//")
                            && !path.contains('\\')
                            && !path.split('/').any(|part| matches!(part, "." | ".."))
                    }
                }
        })
    }
}

static EDIT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Reassign old profile names to stable ids in a single atomic file replacement.
/// A retry after an interrupted migration leaves previously converted groups alone.
pub fn migrate(path: &Path, ids: &std::collections::HashMap<Owner, u64>) -> io::Result<()> {
    let _guard = EDIT.lock().unwrap_or_else(|e| e.into_inner());
    let mut groups = read_groups(path)?;
    let mut owners = HashSet::new();
    let mut changed = false;
    for group in &mut groups {
        if let Owner::Sftp {
            host, port, user, ..
        } = &group.owner
            && let Some(&id) = ids.get(&group.owner)
        {
            group.owner = Owner::Server {
                id,
                host: host.clone(),
                port: *port,
                user: user.clone(),
            };
            changed = true;
        }
        if !group.owner.accepts(&group.paths) || !owners.insert(group.owner.clone()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if changed {
        write_json(path, &groups)?;
    }
    Ok(())
}

fn read_groups(path: &Path) -> io::Result<Vec<Group>> {
    let groups: Vec<Group> = read_json(path)?;
    let mut owners = HashSet::with_capacity(groups.len());
    for group in &groups {
        if !owners.insert(&group.owner) || !group.owner.accepts(&group.paths) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if !group.labels.is_empty() {
            let paths: HashSet<_> = group.paths.iter().collect();
            if group.labels.iter().any(|(path, labels)| {
                !paths.contains(path) || !valid_label(&labels.name) || !valid_label(&labels.group)
            }) {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }
    Ok(groups)
}

/// Read bookmarks in their saved order, returning an empty list for a new owner.
///
/// # Errors
/// Returns an error for an unreadable file, ambiguous groups or unsupported paths.
pub fn load(path: &Path, owner: &Owner) -> io::Result<Vec<String>> {
    Ok(read_groups(path)?
        .into_iter()
        .find(|group| &group.owner == owner)
        .map(|group| group.paths)
        .unwrap_or_default())
}

/// Replace one owner's bookmarks if they still match the list the caller edited.
///
/// # Errors
/// Returns [`io::ErrorKind::ResourceBusy`] for a stale edit. Invalid data and file
/// access failures also return errors and leave the existing file intact.
pub fn save(path: &Path, owner: Owner, previous: &[String], paths: &[String]) -> io::Result<()> {
    let _guard = EDIT.lock().unwrap_or_else(|e| e.into_inner());
    if !owner.accepts(paths) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut groups = read_groups(path)?;
    let ix = groups.iter().position(|g| g.owner == owner);
    if ix.map_or(&[][..], |i| &groups[i].paths) != previous {
        return Err(io::ErrorKind::ResourceBusy.into());
    }
    let mut labels = ix.map(|ix| groups.remove(ix).labels).unwrap_or_default();
    if !paths.is_empty() {
        let kept: HashSet<_> = paths.iter().collect();
        labels.retain(|p, _| kept.contains(p));
        groups.push(Group {
            owner,
            paths: paths.to_vec(),
            labels,
        });
    }
    write_json(path, &groups)
}

/// Read old path-only lists and named favorites in their original order.
pub fn load_bookmarks(path: &Path, owner: &Owner) -> io::Result<Vec<Bookmark>> {
    Ok(read_groups(path)?
        .iter()
        .find(|g| &g.owner == owner)
        .map(Group::bookmarks)
        .unwrap_or_default())
}

/// Commit names, group membership and order together. Detect concurrent renames
/// even if neither the paths nor their order have changed.
pub fn save_bookmarks(
    path: &Path,
    owner: Owner,
    previous: &[Bookmark],
    items: &[Bookmark],
) -> io::Result<()> {
    let paths = items
        .iter()
        .map(|item| item.path.clone())
        .collect::<Vec<_>>();
    if !owner.accepts(&paths) || !items.iter().all(Bookmark::valid_labels) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let _guard = EDIT.lock().unwrap_or_else(|e| e.into_inner());
    let mut groups = read_groups(path)?;
    let existing = groups
        .iter()
        .position(|g| g.owner == owner)
        .map(|i| groups.remove(i));
    if existing.as_ref().map(Group::bookmarks).unwrap_or_default() != previous {
        return Err(io::ErrorKind::ResourceBusy.into());
    }
    if !paths.is_empty() {
        let labels = items
            .iter()
            .filter(|item| !item.name.is_empty() || !item.group.is_empty())
            .map(|item| {
                (
                    item.path.clone(),
                    Labels {
                        name: item.name.clone(),
                        group: item.group.clone(),
                    },
                )
            })
            .collect();
        groups.push(Group {
            owner,
            paths,
            labels,
        });
    }
    write_json(path, &groups)
}

#[cfg(test)]
mod tests;
