//! Mount a named rclone profile in the file manager, without shell expansion.
//!
//! The CLI does not offer a portable compare-and-swap operation across providers.
//! These mounts only list and export. They can never be move/delete targets.

mod process;
#[cfg(test)]
mod tests;
use itinavis_files::{Entry, FileSource, Kind, Location, Publication, TreeListing, child_path};
use process::Program;
use serde::Deserialize;
use std::collections::HashSet;
use std::io::{self, ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// Display-only references from rclone listremotes. Backend settings and
/// free-form descriptions are intentionally not exposed.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Remote {
    #[serde(alias = "Name")]
    pub name: String,
    #[serde(rename = "type", alias = "Type")]
    pub backend: String,
}

/// Enumerate configured names and types on request, without opening a mount.
pub fn remotes() -> io::Result<Vec<Remote>> {
    Program::locate()?.remotes()
}

/// Mount a configured remote. Only a profile name and an optional relative
/// subdirectory are accepted, never inline backend options or local paths.
pub fn connect(remote: &str, root: &str, read_only: bool) -> io::Result<Location> {
    if !read_only {
        return Err(io::Error::new(
            ErrorKind::Unsupported,
            "rclone mounts support reading only",
        ));
    }
    validate_mount(remote, root)?;
    Ok(mount(remote, root, Program::locate()?))
}

fn mount(remote: &str, root: &str, tool: Program) -> Location {
    Location {
        path: "/".into(),
        source: Arc::new(Mount {
            namespace: format!("rclone:{remote}"),
            remote: remote.to_owned(),
            root: root.trim_end_matches('/').to_owned(),
            tool,
        }),
    }
}

fn invalid() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidInput,
        "Invalid rclone remote or relative path",
    )
}

fn validate_mount(remote: &str, root: &str) -> io::Result<()> {
    // A single letter before a colon is a drive on Windows.
    if remote.len() < 2
        || remote.len() > 255
        || remote.trim() != remote
        || !remote.as_bytes()[0].is_ascii_alphanumeric()
        || !remote
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b" ._+-@".contains(&c))
    {
        return Err(invalid());
    }
    if !root.is_empty() {
        for name in root.strip_suffix('/').unwrap_or(root).split('/') {
            validate_name(name)?;
        }
    }
    Ok(())
}

fn validate_name(value: &str) -> io::Result<()> {
    if value.is_empty()
        || matches!(value, "." | "..")
        || value.contains([':', '/', '\\'])
        || value.chars().any(char::is_control)
        || value.ends_with(['.', ' '])
    {
        return Err(invalid());
    }
    Ok(())
}

struct Mount {
    remote: String,
    namespace: String,
    root: String,
    tool: Program,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    path: String,
    name: String,
    is_dir: bool,
    size: i64,
    mod_time: Option<String>,
}

impl Item {
    fn entry(&self, parent: &Path) -> io::Result<Entry> {
        validate_name(&self.name)?;
        let path = child_path(parent, self.name.as_ref())?;
        let (kind, size) = if self.is_dir {
            (Kind::Folder, None)
        } else {
            (Kind::File, self.size.try_into().ok())
        };
        let mut entry = Entry::posix(path, kind, size);
        entry.metadata.modified = self
            .mod_time
            .as_ref()
            .and_then(|time| chrono::DateTime::parse_from_rfc3339(time).ok())
            .map(Into::into);
        Ok(entry)
    }
}

impl Mount {
    fn relative(&self, path: &Path) -> io::Result<String> {
        let mut parts = path.components();
        if parts.next() != Some(Component::RootDir) {
            return Err(invalid());
        }
        let mut location = self.root.clone();
        for part in parts {
            let Component::Normal(name) = part else {
                return Err(invalid());
            };
            let name = name.to_str().ok_or_else(invalid)?;
            validate_name(name)?;
            if !location.is_empty() {
                location.push('/');
            }
            location.push_str(name);
        }
        Ok(location)
    }

    fn address(&self, path: &Path) -> io::Result<String> {
        Ok(format!("{}:{}", self.remote, self.relative(path)?))
    }

    fn stat(&self, file: &Path) -> io::Result<Entry> {
        let parent = file.parent().ok_or_else(invalid)?;
        let item: Item = self
            .tool
            .json(&self.address(file)?, &["--stat"], &|| Ok(()))?;
        let entry = item.entry(parent)?;
        if entry.path != file {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Ambiguous rclone item",
            ));
        }
        Ok(entry)
    }

    fn read_file(&self, file: &Path, limit: Option<u64>) -> io::Result<Box<dyn Read + Send>> {
        let entry = self.stat(file)?;
        if entry.kind != Kind::File {
            return Err(ErrorKind::IsADirectory.into());
        }
        let len = entry.size.ok_or(ErrorKind::Unsupported)?;
        let requested = limit.unwrap_or(len).min(len);
        let parent = self.address(file.parent().ok_or_else(invalid)?)?;
        let name = file
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(invalid)?;
        // cat applied to a directory would concatenate all of its children.
        // Limit it to one literal filename even if the remote item changes type.
        self.tool.cat(&parent, name, requested, limit.is_some())
    }
}

impl FileSource for Mount {
    fn publication(&self) -> Publication {
        Publication::ReadOnly
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn transfer_endpoint(&self) -> Option<(&str, u16)> {
        Some((&self.namespace, 0))
    }
    fn storage_path(&self, path: &Path) -> PathBuf {
        self.relative(path)
            .map_or_else(|_| path.to_owned(), |p| Path::new("/").join(p))
    }
    fn display_path(&self, path: &Path) -> String {
        self.address(path)
            .unwrap_or_else(|_| self.namespace.clone())
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.list_checked(folder, &|| Ok(()))
    }
    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.list(folder)
    }
    fn is_link(&self, path: &Path) -> io::Result<bool> {
        self.relative(path).map(|_| false)
    }
    fn list_checked(
        &self,
        folder: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Vec<Entry>> {
        let items: Vec<Item> = self
            .tool
            .json(&self.address(folder)?, &["--max-depth=1"], check)?;
        let mut names = HashSet::new();
        items
            .into_iter()
            .map(|item| {
                check()?;
                if item.path != item.name || !names.insert(item.name.clone()) {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "Ambiguous rclone listing",
                    ));
                }
                item.entry(folder)
            })
            .collect()
    }
    fn flat_tree(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<TreeListing>> {
        let items: Vec<Item> = self.tool.json(
            &self.address(root)?,
            &["--recursive", "--no-modtime"],
            check,
        )?;
        let mut result = TreeListing::from([(root.to_owned(), Vec::new())]);
        let mut paths = HashSet::new();
        for item in items {
            check()?;
            let mut parent = root.to_owned();
            let mut parts = item.path.rsplit('/');
            if parts.next() != Some(item.name.as_str()) {
                return Err(ErrorKind::InvalidData.into());
            }
            for part in parts.rev() {
                validate_name(part)?;
                parent = child_path(&parent, part.as_ref())?;
            }
            let entry = item.entry(&parent)?;
            if !paths.insert(entry.path.clone()) {
                return Err(ErrorKind::InvalidData.into());
            }
            if entry.kind == Kind::Folder {
                result.entry(entry.path.clone()).or_default();
            }
            result.entry(parent).or_default().push(entry);
        }
        if result
            .keys()
            .any(|folder| folder != root && !paths.contains(folder))
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Missing rclone directory entry",
            ));
        }
        Ok(Some(result))
    }
    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        if path.parent().is_none() {
            return self
                .relative(path)
                .map(|_| Some(Entry::posix(path.to_owned(), Kind::Folder, None)));
        }
        match self.stat(path) {
            Ok(entry) => Ok(Some(entry)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn open(&self, file: &Path) -> io::Result<Box<dyn Read + Send>> {
        self.read_file(file, None)
    }
    fn preview(&self, file: &Path, limit: u64) -> io::Result<Box<dyn Read + Send>> {
        self.read_file(file, Some(limit))
    }
}
