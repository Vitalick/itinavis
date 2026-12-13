mod versions;

use super::keys::{decode, encode, key};
use itinavis_files::{Entry, FileSource, Kind, Listing, Publication, TreeListing};
use itinavis_s3::{Client, Object};
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};

pub(super) struct Mount {
    pub client: Client,
    pub namespace: String,
    pub bucket: String,
    pub prefix: String,
    pub read_only: bool,
}

fn entry(path: PathBuf, object: Object) -> Entry {
    let mut e = Entry::posix(path, Kind::File, Some(object.size));
    e.metadata.modified = object.modified;
    e
}

// Identity for the existing transfer manifest. A mutation also sends the
// server's own entity tag as the condition, never a reconstructed hash.
fn revision(o: &Object) -> u128 {
    use ring::digest::{Context, SHA256};
    let mut digest = Context::new(&SHA256);
    // In particular, "dir" and its marker "dir/" can both have the
    // empty-content ETag and no version ID. They are separate objects.
    digest.update(&(o.key.len() as u64).to_le_bytes());
    digest.update(o.key.as_bytes());
    digest.update(o.etag.as_bytes());
    digest.update(&[0]);
    digest.update(o.version_id.as_deref().unwrap_or("").as_bytes());
    digest.update(&o.size.to_le_bytes());
    u128::from_be_bytes(digest.finish().as_ref()[..16].try_into().unwrap())
}

fn alias(path: &Path) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|s| s.ends_with("~p"))
}

// A key "a" may coexist with a prefix "a/". Keep both addressable even
// when the common prefix and the exact object are returned on different pages.
fn distinguish(entries: &mut [Entry]) -> io::Result<()> {
    let mut names = HashSet::new();
    for item in entries.iter().filter(|e| e.kind == Kind::File) {
        if !names.insert(item.path.clone()) {
            return Err(ErrorKind::InvalidData.into());
        }
    }
    for item in entries.iter_mut().filter(|e| e.kind == Kind::Folder) {
        if names.contains(&item.path) {
            let mut name = item
                .path
                .file_name()
                .ok_or(ErrorKind::InvalidData)?
                .to_os_string();
            name.push("~p");
            item.path.set_file_name(name);
        }
        if !names.insert(item.path.clone()) {
            return Err(ErrorKind::InvalidData.into());
        }
    }
    Ok(())
}

impl Mount {
    fn writable(&self) -> io::Result<()> {
        if self.read_only {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    fn checked_object(&self, key: &str, expected: Option<u128>) -> io::Result<Object> {
        let o = self.client.head(key)?.ok_or(ErrorKind::NotFound)?;
        if Some(revision(&o)) != expected || o.etag.is_empty() {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(o)
    }

    fn info(&self, path: &Path) -> io::Result<Option<Object>> {
        if path.parent().is_none() || alias(path) {
            return Ok(None);
        }
        self.client.head(&key(&self.prefix, path, false)?)
    }

    fn list_recursive(
        &self,
        folder: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<TreeListing> {
        let prefix = key(&self.prefix, folder, true)?;
        let mut by_parent = TreeListing::from([(folder.to_owned(), Vec::new())]);
        let mut token = None;
        let mut seen = HashSet::new();
        let mut slash_objects = HashSet::new();
        loop {
            check()?;
            let page = self.client.list(&prefix, true, token.as_deref())?;
            if !page.prefixes.is_empty() {
                return Err(ErrorKind::InvalidData.into());
            }
            for o in page.objects {
                check()?;
                // Empty markers are hidden in the projected tree, so the
                // final duplicate-name check would miss a conflicting page.
                if o.key.ends_with('/') && !slash_objects.insert(o.key.clone()) {
                    return Err(ErrorKind::InvalidData.into());
                }
                let rest = o.key.strip_prefix(&prefix).ok_or(ErrorKind::InvalidData)?;
                let mut parts = rest.split('/').peekable();
                let mut parent = folder.to_owned();
                while let Some(part) = parts.next() {
                    if parts.peek().is_none() {
                        if !part.is_empty() || o.size > 0 {
                            let name = if part.is_empty() {
                                "~self".into()
                            } else {
                                encode(part)
                            };
                            by_parent
                                .get_mut(&parent)
                                .unwrap()
                                .push(entry(parent.join(name), o));
                        }
                        break;
                    }
                    let child = parent.join(encode(part));
                    if !by_parent.contains_key(&child) {
                        by_parent.get_mut(&parent).unwrap().push(Entry::posix(
                            child.clone(),
                            Kind::Folder,
                            None,
                        ));
                        by_parent.insert(child.clone(), Vec::new());
                    }
                    parent = child;
                }
            }
            token = page.next;
            let Some(t) = &token else { break };
            if !seen.insert(t.clone()) {
                return Err(ErrorKind::InvalidData.into());
            }
        }
        let mut result = HashMap::new();
        let mut work = vec![(folder.to_owned(), folder.to_owned())];
        while let Some((original, projected)) = work.pop() {
            check()?;
            let mut items = by_parent.remove(&original).ok_or(ErrorKind::InvalidData)?;
            distinguish(&mut items)?;
            for item in &mut items {
                let name = item
                    .path
                    .file_name()
                    .and_then(OsStr::to_str)
                    .ok_or(ErrorKind::InvalidData)?;
                let child = projected.join(name);
                if item.kind == Kind::Folder {
                    work.push((
                        original.join(name.strip_suffix("~p").unwrap_or(name)),
                        child.clone(),
                    ));
                }
                item.path = child;
            }
            result.insert(projected, items);
        }
        Ok(result)
    }
}

impl FileSource for Mount {
    fn versions(&self) -> Option<&dyn itinavis_files::versions::VersionStore> {
        Some(self)
    }
    fn virtual_directories(&self) -> bool {
        true
    }
    fn copy_new_checked(&self, from: &Path, to: &Path, expected: Option<u128>) -> io::Result<bool> {
        self.writable()?;
        let source = self.checked_object(&key(&self.prefix, from, false)?, expected)?;
        self.client
            .copy_new(&source, &key(&self.prefix, to, false)?)?;
        Ok(true)
    }
    fn resolve_uri(&self, uri: &str) -> Option<PathBuf> {
        let root = format!("s3://{}/{}", self.bucket, self.prefix);
        let mut path = PathBuf::from("/");
        if uri == root || uri == root.strip_suffix('/')? {
            return Some(path);
        }
        let relative = uri.strip_prefix(&root)?;
        for part in relative.strip_suffix('/').unwrap_or(relative).split('/') {
            path.push(encode(part));
        }
        Some(path)
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn is_link(&self, _: &Path) -> io::Result<bool> {
        Ok(false)
    }
    fn transfer_endpoint(&self) -> Option<(&str, u16)> {
        Some((&self.namespace, 0))
    }
    fn publication(&self) -> Publication {
        if self.read_only {
            Publication::ReadOnly
        } else {
            Publication::Conditional
        }
    }
    fn storage_path(&self, path: &Path) -> PathBuf {
        let mut result = PathBuf::from("/").join(&self.bucket);
        if !self.prefix.is_empty() {
            for part in self
                .prefix
                .strip_suffix('/')
                .unwrap_or(&self.prefix)
                .split('/')
            {
                result.push(encode(part));
            }
        }
        for part in path.iter().skip(1) {
            let name = part.to_string_lossy();
            result.push(name.strip_suffix("~p").unwrap_or(&name));
        }
        result
    }
    fn display_path(&self, path: &Path) -> String {
        let key = key(&self.prefix, path, false)
            .or_else(|_| key(&self.prefix, path, true))
            .unwrap_or_default();
        format!("s3://{}/{}", self.bucket, key)
    }
    fn transfer_name(&self, path: &Path) -> io::Result<OsString> {
        let n = path
            .file_name()
            .and_then(OsStr::to_str)
            .ok_or(ErrorKind::InvalidInput)?;
        Ok(decode(n)?.into())
    }
    fn child(&self, parent: &Path, name: &OsStr) -> io::Result<PathBuf> {
        let name = name.to_str().ok_or(ErrorKind::InvalidInput)?;
        if name.contains(['/', '\0']) || name.is_empty() || matches!(name, "." | "..") {
            return Err(ErrorKind::InvalidInput.into());
        }
        Ok(parent.join(encode(name)))
    }
    fn list_page(&self, folder: &Path, token: Option<&str>) -> io::Result<Listing> {
        let prefix = key(&self.prefix, folder, true)?;
        let page = self.client.list(&prefix, false, token)?;
        let mut entries = Vec::with_capacity(page.objects.len() + page.prefixes.len());
        for sub in page.prefixes {
            let name = sub
                .strip_prefix(&prefix)
                .and_then(|s| s.strip_suffix('/'))
                .filter(|n| !n.contains('/'))
                .ok_or(ErrorKind::InvalidData)?;
            entries.push(Entry::posix(folder.join(encode(name)), Kind::Folder, None));
        }
        for o in page.objects {
            let name = o
                .key
                .strip_prefix(&prefix)
                .filter(|n| !n.contains('/'))
                .ok_or(ErrorKind::InvalidData)?;
            if name.is_empty() && o.size == 0 {
                continue;
            }
            let name = if name.is_empty() {
                "~self".into()
            } else {
                encode(name)
            };
            entries.push(entry(folder.join(name), o));
        }
        Ok(Listing {
            entries,
            next: page.next,
        })
    }
    fn finish_listing(&self, entries: &mut [Entry]) -> io::Result<()> {
        distinguish(entries)
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.list_checked(folder, &|| Ok(()))
    }
    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.list(folder)
    }
    fn flat_tree(
        &self,
        root: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<TreeListing>> {
        self.list_recursive(root, check).map(Some)
    }
    fn transfer_id(&self, path: &Path) -> io::Result<Option<u128>> {
        if let Some(o) = self.info(path)? {
            return Ok(Some(revision(&o)));
        }
        if path.parent().is_none() {
            return Ok(None);
        }
        Ok(self
            .client
            .head(&key(&self.prefix, path, true)?)?
            .filter(|o| o.size == 0)
            .map(|o| revision(&o)))
    }
    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        if let Some(o) = self.info(path)? {
            return Ok(Some(entry(path.to_owned(), o)));
        }
        let prefix = key(&self.prefix, path, true)?;
        let mut token = None;
        let mut seen = HashSet::new();
        loop {
            let page = self.client.list(&prefix, false, token.as_deref())?;
            if path.parent().is_none() || !page.objects.is_empty() || !page.prefixes.is_empty() {
                return Ok(Some(Entry::posix(path.to_owned(), Kind::Folder, None)));
            }
            // A filtered or sparse page may be empty yet have a successor.
            // Only the last page can confirm that a prefix does not exist.
            let Some(next) = page.next else {
                return Ok(None);
            };
            if !seen.insert(next.clone()) {
                return Err(ErrorKind::InvalidData.into());
            }
            token = Some(next);
        }
    }
    fn open(&self, file: &Path) -> io::Result<Box<dyn Read + Send>> {
        self.client.open(&key(&self.prefix, file, false)?)
    }
    fn open_checked(
        &self,
        file: &Path,
        expected: Option<u128>,
    ) -> io::Result<Box<dyn Read + Send>> {
        let key = key(&self.prefix, file, false)?;
        let o = self.checked_object(&key, expected)?;
        self.client.open_if_match(&key, &o.etag)
    }
    fn preview(&self, file: &Path, limit: u64) -> io::Result<Box<dyn Read + Send>> {
        let key = key(&self.prefix, file, false)?;
        let o = self.client.head(&key)?.ok_or(ErrorKind::NotFound)?;
        if o.size == 0 {
            return Ok(Box::new(io::empty()));
        }
        self.client.range(&key, 0, o.size.min(limit))
    }
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        self.writable()?;
        if path.parent().is_none() {
            return Err(ErrorKind::InvalidInput.into());
        }
        self.client
            .write_new(&key(&self.prefix, path, true)?, &mut io::empty())
            .map(|_| ())
    }
    fn write_new(&self, path: &Path, input: &mut dyn Read) -> io::Result<()> {
        self.publish(path, None, input)
    }
    fn publish(&self, path: &Path, expected: Option<u128>, input: &mut dyn Read) -> io::Result<()> {
        self.writable()?;
        let key = key(&self.prefix, path, false)?;
        if let Some(id) = expected {
            let o = self.checked_object(&key, Some(id))?;
            self.client.replace(&key, &o.etag, input)?;
        } else {
            self.client.write_new(&key, input)?;
        }
        Ok(())
    }
    fn remove_checked(&self, path: &Path, kind: Kind, expected: Option<u128>) -> io::Result<()> {
        self.writable()?;
        if path.parent().is_none() || kind == Kind::Other {
            return Err(ErrorKind::InvalidInput.into());
        }
        let key = key(&self.prefix, path, kind == Kind::Folder)?;
        if kind == Kind::Folder {
            if !self.list(path)?.is_empty() {
                return Err(ErrorKind::DirectoryNotEmpty.into());
            }
            if expected.is_none() {
                return Ok(());
            }
        }
        let object = self.checked_object(&key, expected)?;
        if kind == Kind::Folder && object.size != 0 {
            return Err(ErrorKind::InvalidData.into());
        }
        self.client.delete(&key, &object.etag)
    }
}
