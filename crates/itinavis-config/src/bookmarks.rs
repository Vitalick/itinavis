//! Ordered bookmarks scoped to the local computer or a saved SFTP identity.

use crate::{read_json, write_json};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io, path::Path};

/// An owner includes the remote endpoint so a reused profile name cannot redirect bookmarks.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Owner {
    /// Local bookmarks are shared by all local panes.
    Local,
    /// Bookmarks for a saved profile and server account.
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
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    owner: Owner,
    paths: Vec<String>,
}

impl Owner {
    fn accepts(&self, paths: &[String]) -> bool {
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
                    Self::Sftp { .. } => {
                        path.starts_with('/')
                            && !path.starts_with("//")
                            && !path.contains('\\')
                            && !path.split('/').any(|part| matches!(part, "." | ".."))
                    }
                }
        })
    }
}

fn read_groups(path: &Path) -> io::Result<Vec<Group>> {
    let groups: Vec<Group> = read_json(path)?;
    let mut owners = HashSet::with_capacity(groups.len());
    for group in &groups {
        if !owners.insert(&group.owner) || !group.owner.accepts(&group.paths) {
            return Err(io::ErrorKind::InvalidData.into());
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
    if !owner.accepts(paths) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut groups = read_groups(path)?;
    let ix = groups.iter().position(|g| g.owner == owner);
    if ix.map_or(&[][..], |i| &groups[i].paths) != previous {
        return Err(io::ErrorKind::ResourceBusy.into());
    }
    if let Some(ix) = ix {
        groups.remove(ix);
    }
    if !paths.is_empty() {
        groups.push(Group {
            owner,
            paths: paths.to_vec(),
        });
    }
    write_json(path, &groups)
}

#[cfg(test)]
mod tests;
