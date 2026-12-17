//! Parse GNU find's NUL-delimited metadata. Reject the entire snapshot on
//! disagreement with SFTP, malformed paths or a truncated record.
use super::{Entry, FileSource, Kind, Path, Remote, child, io, wire};
use itinavis_files::{FolderSummary, ScanFailure, TreeListing, TreeUpdate};
use std::{
    collections::{HashMap, HashSet},
    io::ErrorKind::InvalidData,
    time::{Duration, UNIX_EPOCH},
};

// SFTP accepts trailing separators. Use the same non-following path for
// lstat and the command, which only accepts a canonical absolute path.
fn scan_root(root: &Path) -> io::Result<String> {
    let mut path = wire(root)?;
    path.truncate(path.trim_end_matches('/').len().max(1));
    Ok(path)
}

fn summary_line(line: &[u8]) -> io::Result<FolderSummary> {
    let text = str::from_utf8(line).map_err(|_| InvalidData)?;
    let mut fields = text.split(' ');
    let mut number = || {
        fields
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or(InvalidData)
    };
    let summary = FolderSummary {
        bytes: number()?,
        files: number()?,
        folders: number()?,
        skipped: number()?,
    };
    if fields.next().is_some() || summary.folders == 0 || (summary.files == 0 && summary.bytes != 0)
    {
        return Err(InvalidData.into());
    }
    Ok(summary)
}

pub(super) fn summary(
    remote: &Remote,
    root: &Path,
    check: &dyn Fn() -> io::Result<()>,
) -> io::Result<FolderSummary> {
    let path = scan_root(root)?;
    let root = Path::new(&path);
    let dir = remote
        .transfer_info(root)?
        .filter(|e| e.kind == Kind::Folder)
        .ok_or_else(|| io::Error::other(ScanFailure::RootUnavailable))?;
    let mut inventory = Inventory::default();
    let mut header = Vec::new();
    let mut summary = None;
    remote.connection.du(&path, check, &mut |mut data| {
        if summary.is_none() {
            let end = data.iter().position(|&b| b == b'\n').unwrap_or(data.len());
            if header.len() + end > 96 {
                return Err(InvalidData.into());
            }
            header.extend_from_slice(&data[..end]);
            if end == data.len() {
                return Ok(());
            }
            summary = Some(summary_line(&header)?);
            data = &data[end + 1..];
        }
        inventory.feed(&dir, data, &mut |_| {})
    })?;
    let tree = inventory.finish(&mut |_| {})?;
    let actual = remote.list_checked(root, check)?;
    if !matches_root(&actual, &tree[root]) {
        return Err(io::Error::other(ScanFailure::RootMismatch));
    }
    summary.ok_or_else(|| InvalidData.into())
}

pub(super) fn snapshot(
    remote: &Remote,
    root: &Path,
    levels: Option<u32>,
    check: &dyn Fn() -> io::Result<()>,
    report: &mut dyn FnMut(TreeUpdate),
) -> io::Result<TreeListing> {
    let path = scan_root(root)?;
    let root = Path::new(&path);
    let dir = remote
        .transfer_info(root)?
        .filter(|e| e.kind == Kind::Folder)
        .ok_or_else(|| io::Error::other(ScanFailure::RootUnavailable))?;
    check()?;
    let mut inventory = Inventory::default();
    remote.connection.tree(&path, levels, check, &mut |data| {
        inventory.feed(&dir, data, report)
    })?;
    let tree = inventory.finish(report)?;
    // A subsystem can have a different root from the shell associated
    // with the very same login. Verify its first level before accepting.
    let actual = remote.list_checked(root, check)?;
    if !matches_root(&actual, &tree[root]) {
        return Err(io::Error::other(ScanFailure::RootMismatch));
    }
    Ok(tree)
}

fn matches_root(actual: &[Entry], files: &[Entry]) -> bool {
    if actual.len() != files.len() {
        return false;
    }
    let by_path: HashMap<_, _> = files.iter().map(|e| (&e.path, e)).collect();
    actual.iter().all(|e| {
        by_path.get(&e.path).is_some_and(|f| {
            e.kind == f.kind
                && e.size == f.size
                && e.metadata.modified == f.metadata.modified
                && (e.metadata.symlink == Some(true)) == (f.metadata.symlink == Some(true))
        })
    })
}

// Consume records as they arrive, even when a chunk splits a UTF-8 code
// point. Only an incomplete record needs to survive across SSH messages.
#[derive(Default)]
struct Inventory {
    tail: Vec<u8>,
    entries: TreeListing,
    seen: HashSet<String>,
    path_bytes: usize,
    branch: Option<TreeUpdate>,
}

impl Inventory {
    fn feed(
        &mut self,
        dir: &Entry,
        data: &[u8],
        report: &mut dyn FnMut(TreeUpdate),
    ) -> io::Result<()> {
        let mut chunk = std::mem::take(&mut self.tail);
        chunk.extend_from_slice(data);
        let mut start = 0;
        let mut fields = 0;
        for (i, &b) in chunk.iter().enumerate() {
            if b == 0 {
                fields += 1;
                if fields == 4 {
                    let record = str::from_utf8(&chunk[start..i])
                        .map_err(|_| io::Error::other(ScanFailure::Encoding))?;
                    self.record(dir, record, report)?;
                    start = i + 1;
                    fields = 0;
                }
            }
        }
        if chunk.len() - start > 8192 {
            return Err(InvalidData.into());
        }
        chunk.drain(..start);
        self.tail = chunk;
        if let Some(update) = &self.branch {
            report(update.clone());
        }
        Ok(())
    }

    fn finish(mut self, report: &mut dyn FnMut(TreeUpdate)) -> io::Result<TreeListing> {
        if !self.tail.is_empty() || self.entries.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.complete_branch(report);
        Ok(self.entries)
    }

    fn complete_branch(&mut self, report: &mut dyn FnMut(TreeUpdate)) {
        if let Some(mut item) = self.branch.take() {
            item.complete = true;
            report(item);
        }
    }

    fn record(
        &mut self,
        dir: &Entry,
        record: &str,
        report: &mut dyn FnMut(TreeUpdate),
    ) -> io::Result<()> {
        let mut fields = record.split('\0');
        let ty = fields.next().ok_or(InvalidData)?;
        let bytes = fields
            .next()
            .ok_or(InvalidData)?
            .parse::<u64>()
            .map_err(|_| InvalidData)?;
        let mut metadata = fields.next().ok_or(InvalidData)?.split(' ');
        let timestamp = metadata.next().ok_or(InvalidData)?;
        // Legacy SSH providers return only the timestamp.
        let attrs = if let Some(mode) = metadata.next() {
            let mode = u32::from_str_radix(mode, 8).map_err(|_| InvalidData)?;
            let uid = metadata
                .next()
                .ok_or(InvalidData)?
                .parse::<u32>()
                .map_err(|_| InvalidData)?;
            let gid = metadata
                .next()
                .ok_or(InvalidData)?
                .parse::<u32>()
                .map_err(|_| InvalidData)?;
            if metadata.next().is_some() || mode > 0o7777 {
                return Err(InvalidData.into());
            }
            Some((mode, uid, gid))
        } else {
            None
        };
        let (seconds, fraction) = timestamp.split_once('.').ok_or(InvalidData)?;
        if fraction.is_empty() || !fraction.bytes().all(|c| c.is_ascii_digit()) {
            return Err(InvalidData.into());
        }
        // SFTP v3 timestamps have one-second precision.
        let modified = UNIX_EPOCH
            .checked_add(Duration::from_secs(
                seconds.parse::<u64>().map_err(|_| InvalidData)?,
            ))
            .ok_or(InvalidData)?;
        let name = fields.next().ok_or(InvalidData)?;
        let kind = match ty {
            "d" => Kind::Folder,
            "f" => Kind::File,
            "l" | "b" | "c" | "p" | "s" => Kind::Other,
            _ => return Err(InvalidData.into()),
        };
        if self.entries.is_empty() {
            if !name.is_empty() || kind != Kind::Folder {
                return Err(InvalidData.into());
            }
            if dir.metadata.modified != Some(modified) {
                return Err(io::Error::other(ScanFailure::RootChanged));
            }
            self.entries.insert(dir.path.clone(), Vec::new());
            return Ok(());
        }
        // Bound both the index and its serialized copy across the plugin ABI.
        self.path_bytes = self
            .path_bytes
            .saturating_add(dir.path.as_os_str().len() + name.len());
        if self.seen.len() >= 200_000 {
            return Err(io::Error::other(ScanFailure::EntryLimit));
        }
        if name.len() > 4096 || self.path_bytes > 32 << 20 {
            return Err(io::Error::other(ScanFailure::PathLimit));
        }
        if !self.seen.insert(name.to_owned()) {
            return Err(InvalidData.into());
        }
        let mut path = dir.path.clone();
        for part in name.split('/') {
            // Validate every POSIX component without repeatedly copying
            // the entire parent path of a deep directory.
            path.push(child(Path::new(""), part)?);
        }
        let parent = path.parent().ok_or(InvalidData)?;
        let children = self.entries.get_mut(parent).ok_or(InvalidData)?;
        let mut entry = Entry::posix(path.clone(), kind, (kind == Kind::File).then_some(bytes));
        if let Some((mode, uid, gid)) = attrs {
            entry.metadata.permissions = Some(mode);
            entry.metadata.uid = Some(uid);
            entry.metadata.gid = Some(gid);
        }
        entry.metadata.modified = Some(modified);
        entry.metadata.symlink = (kind == Kind::Other).then_some(ty == "l");
        children.push(entry);
        if kind == Kind::Folder {
            self.entries.insert(path, Vec::new());
        }

        // find visits a whole subtree before the next sibling. Publish
        // absolute counters for that branch once per chunk or on exit.
        if !name.contains('/') {
            self.complete_branch(report);
            if kind != Kind::Other {
                self.branch = Some(TreeUpdate {
                    name: name.into(),
                    kind,
                    bytes: 0,
                    files: 0,
                    folders: 0,
                    complete: false,
                });
            }
        }
        if let Some(row) = &mut self.branch {
            if name.split('/').next() != Some(&row.name) {
                return Err(InvalidData.into());
            }
            if kind == Kind::File {
                row.files += 1;
                row.bytes = row.bytes.checked_add(bytes).ok_or(InvalidData)?;
            } else if kind == Kind::Folder {
                row.folders += 1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
fn parse(dir: &Entry, data: &[u8], check: &dyn Fn() -> io::Result<()>) -> io::Result<TreeListing> {
    let mut inventory = Inventory::default();
    for piece in data.chunks(7) {
        check()?;
        inventory.feed(dir, piece, &mut |_| {})?;
    }
    inventory.finish(&mut |_| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> Entry {
        let mut dir = Entry::posix("/srv/apps".into(), Kind::Folder, None);
        dir.metadata.modified = Some(UNIX_EPOCH + Duration::from_secs(19));
        dir
    }

    fn record(kind: &str, name: &str) -> String {
        format!("{kind}\0{}\0{}\0{name}\0", 11, "19.001")
    }

    #[test]
    fn summary_requires_a_complete_bounded_total_and_a_root() {
        let total = summary_line(b"8123 3 2 0").unwrap();
        assert_eq!((total.bytes, total.files, total.folders), (8123, 3, 2));
        assert_eq!(summary_line(b"0 0 1 0").unwrap().files, 0);
        for bad in [
            "",
            "8 1 1",
            "8 0 1 0",
            "0 0 0 0",
            "1 1 1 0 extra",
            "18446744073709551616 1 1 0",
        ] {
            assert!(summary_line(bad.as_bytes()).is_err());
        }
    }

    #[test]
    fn snapshot_keeps_empty_folders_literal_names_and_only_regular_file_bytes() {
        let root = dir();
        let data = record("d", "")
            + &record("d", "empty")
            + &record("d", ".branch")
            + &record("f", ".branch/a\nb ' $")
            + &record("s", ".branch/socket")
            + &record("l", "link");
        let tree = parse(&root, data.as_bytes(), &|| Ok(())).unwrap();
        let children = &tree[&root.path];
        assert_eq!(children.len(), 3);
        assert!(tree[&root.path.join("empty")].is_empty());
        assert!(children[1].hidden);
        assert_eq!(children[2].kind, Kind::Other);
        assert_eq!(children[2].metadata.symlink, Some(true));
        assert_eq!(children[2].size, None);
        assert_eq!(tree[&root.path.join(".branch")][0].size, Some(11));
        assert_eq!(
            tree[&root.path.join(".branch")][1].metadata.symlink,
            Some(false)
        );
        assert!(matches_root(children, children));
        let mut other = children.clone();
        other[0].path = "/srv/apps/unrelated".into();
        assert!(!matches_root(children, &other));
        assert!(!matches_root(&children[1..], children));
    }

    #[test]
    fn fragmented_inventory_reports_the_first_branch_before_eof() {
        let mut inventory = Inventory::default();
        let mut rows = Vec::new();
        let dir = dir();
        let first = record("d", "") + &record("d", "ветка") + &record("f", "ветка/one");
        for b in first.as_bytes() {
            inventory
                .feed(&dir, &[*b], &mut |row| rows.push(row))
                .unwrap();
        }
        let row = rows.last().unwrap();
        assert_eq!(
            (row.name.as_str(), row.bytes, row.complete),
            ("ветка", 11, false)
        );
        let second = record("f", "ветка/two") + &record("d", "empty");
        inventory
            .feed(&dir, second.as_bytes(), &mut |row| rows.push(row))
            .unwrap();
        assert!(
            rows.iter()
                .any(|r| r.name == "ветка" && r.bytes == 22 && r.complete)
        );
        inventory.finish(&mut |row| rows.push(row)).unwrap();
        assert_eq!(rows.last().unwrap().name, "empty");
    }

    #[test]
    fn malformed_incomplete_and_cancelled_snapshots_are_never_published() {
        let root = dir();
        let first = record("d", "");
        for tail in [
            record("l", "link") + &record("f", "link/child"),
            record("f", "../escape"),
            record("f", "/absolute"),
            record("f", "a") + &record("f", "a"),
            record("d", "d") + &record("f", "d//e"),
            record("d", "d") + &record("f", "d/./e"),
            String::from("f\0broken\0"),
            String::from("garbage"),
        ] {
            assert!(parse(&root, format!("{first}{tail}").as_bytes(), &|| Ok(())).is_err());
        }
        let error = parse(&root, first.as_bytes(), &|| {
            Err(io::ErrorKind::Interrupted.into())
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    }
}
