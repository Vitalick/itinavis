//! Read-only filesystem and archive extensions. Paths belong to a private
//! virtual root and must never be treated as paths on the host filesystem.
use super::{Entry, FileSource, Kind, Location, Publication, child_path};
use itinavis_plugins::Addon;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

const LIST_LIMIT: usize = 8 * 1024 * 1024;
const READ_LIMIT: usize = 64 * 1024 * 1024;
const PATH_LIMIT: usize = 4096;

/// Mount a registered filesystem, or a local archive with a supported extension.
/// The first listing is requested by the caller's usual background loader.
pub fn open(addon: Addon, archive: Option<PathBuf>) -> io::Result<Location> {
    let origin = archive.as_ref().map(|path| Location {
        source: Arc::new(super::LocalFiles),
        path: path.clone(),
    });
    mount(addon, archive, origin, None)
}

/// Keep both the original provider and any private working copy alive while browsing.
pub fn open_archive(
    addon: Addon,
    file: Location,
    path: PathBuf,
    temporary: Option<tempfile::TempDir>,
) -> io::Result<Location> {
    mount(addon, Some(path), Some(file), temporary)
}

fn mount(
    addon: Addon,
    archive: Option<PathBuf>,
    origin: Option<Location>,
    temporary: Option<tempfile::TempDir>,
) -> io::Result<Location> {
    let archive = match (addon.kind.as_str(), archive) {
        ("filesystem", None) => None,
        ("archive", Some(file)) if addon.adapter.as_deref() == Some("wcx") => {
            // WCX dispatch is explicit. The module checks the file signature.
            Some(local_archive(&file)?)
        }
        ("archive", Some(file)) => Some(archive_path(&file, &addon.extensions)?),
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    Ok(Location {
        source: Arc::new(Mount {
            addon,
            archive,
            origin,
            _temporary: temporary,
        }),
        path: "/".into(),
    })
}

/// Retain the manifest ID, optional archive and virtual folder only. This
/// works for duplicate and moved tabs without retaining a helper executable.
pub fn snapshot(location: &Location) -> Option<(&str, Option<PathBuf>, PathBuf)> {
    let mount = (location.source.as_ref() as &dyn std::any::Any).downcast_ref::<Mount>()?;
    Some((
        &mount.addon.id,
        mount.archive.as_ref().map(PathBuf::from),
        wire_path(&location.path).ok()?.into(),
    ))
}

/// Revalidate both namespaces before a user-requested reopen. No persisted
/// executable or data from a previous manifest is used to launch a helper.
pub fn reopen(addon: Addon, archive: Option<PathBuf>, folder: &Path) -> io::Result<Location> {
    let path = wire_path(folder)?;
    let mut location = open(addon, archive)?;
    location.path = path.into();
    Ok(location)
}

fn archive_path(file: &Path, extensions: &[String]) -> io::Result<String> {
    if !file
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| extensions.iter().any(|e| ext.eq_ignore_ascii_case(e)))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    local_archive(file)
}

fn local_archive(file: &Path) -> io::Result<String> {
    if !file.is_absolute() || !fs::symlink_metadata(file)?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    file.to_str()
        .map(str::to_owned)
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

struct Mount {
    origin: Option<Location>,
    _temporary: Option<tempfile::TempDir>,
    addon: Addon,
    archive: Option<String>,
}

fn valid_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

fn wire_path(path: &Path) -> io::Result<String> {
    let raw = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let path = if cfg!(windows) {
        raw.replace('\\', "/")
    } else {
        raw.to_owned()
    };
    if path.len() > PATH_LIMIT
        || (path != "/"
            && !path
                .strip_prefix('/')
                .is_some_and(|tail| tail.split('/').all(valid_name)))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(path)
}

fn request(op: &str, path: &Path, archive: Option<&str>) -> io::Result<Value> {
    let path = wire_path(path)?;
    if op == "read" && path == "/" {
        return Err(io::ErrorKind::IsADirectory.into());
    }
    let mut body = json!({"op": op, "path": path});
    if let Some(file) = archive {
        body["archive"] = json!(file);
    }
    Ok(body)
}

#[derive(Deserialize)]
struct Row {
    name: String,
    kind: String,
    size: Option<u64>,
}

fn listing(folder: &Path, bytes: &[u8]) -> io::Result<Vec<Entry>> {
    let rows: Vec<Row> = serde_json::from_slice(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    // The full parent path will be copied for each row, even when its wire
    // representation fits into a small JSON document.
    if rows.len() > 100_000
        || rows.len().saturating_mul(folder.as_os_str().len()) > 16 * 1024 * 1024
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut names = HashSet::with_capacity(rows.len());
    let mut entries = Vec::with_capacity(rows.len());
    for row in &rows {
        if !valid_name(&row.name) || !names.insert(&row.name) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let path = child_path(folder, row.name.as_ref()).map_err(|_| io::ErrorKind::InvalidData)?;
        if path.as_os_str().len() > PATH_LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let kind = match (row.kind.as_str(), row.size) {
            ("file", Some(_)) => Kind::File,
            ("folder", None) => Kind::Folder,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        entries.push(Entry::posix(path, kind, row.size));
    }
    Ok(entries)
}

impl FileSource for Mount {
    fn archive_file(&self) -> Option<&Location> {
        self.origin.as_ref()
    }

    fn publication(&self) -> Publication {
        Publication::ReadOnly
    }

    fn is_remote(&self) -> bool {
        true
    }

    fn display_path(&self, path: &Path) -> String {
        wire_path(path).unwrap_or_else(|_| "/".into())
    }

    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        let body = request("list", folder, self.archive.as_deref())?;
        let data = self.addon.invoke(body, LIST_LIMIT)?;
        listing(folder, &data)
    }

    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.list(folder)
    }

    fn is_link(&self, path: &Path) -> io::Result<bool> {
        // The protocol intentionally exposes only regular files and folders.
        wire_path(path).map(|_| false)
    }

    fn open(&self, file: &Path) -> io::Result<Box<dyn Read + Send>> {
        let body = request("read", file, self.archive.as_deref())?;
        Ok(Box::new(Cursor::new(self.addon.invoke(body, READ_LIMIT)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_have_one_private_root_and_an_optional_fixed_archive() {
        let path = Path::new("/logs").join("журнал.txt");
        assert_eq!(
            request("read", &path, None).unwrap(),
            json!({"op":"read","path":"/logs/журнал.txt"})
        );
        assert_eq!(
            request("list", Path::new("/"), Some("a.zip")).unwrap(),
            json!({"op":"list","path":"/","archive":"a.zip"})
        );
        assert!(request("read", Path::new("/"), None).is_err());
        for path in [
            "",
            "relative",
            "//server/share",
            "/../file",
            "/a/./b",
            "/C:/users",
            "/a//b",
            "/end/",
            "/a\0b",
        ] {
            assert!(request("list", Path::new(path), None).is_err(), "{path:?}");
        }
    }

    #[test]
    fn listing_rejects_malformed_or_ambiguous_children() {
        let root = Path::new("/");
        for name in [
            "",
            ".",
            "..",
            "../file",
            "dir/file",
            "dir\\file",
            "C:test",
            "a\0b",
        ] {
            let input = json!([{"name": name, "kind":"file", "size":0}]);
            assert!(
                listing(root, input.to_string().as_bytes()).is_err(),
                "{name:?}"
            );
        }
        for input in [
            json!([{"name":"a","kind":"symlink"}]),
            json!([{"name":"a","kind":"file"}]),
            json!([{"name":"a","kind":"folder","size":1}]),
            json!([{"name":"a","kind":"folder"},{"name":"a","kind":"file","size":0}]),
        ] {
            assert!(listing(root, input.to_string().as_bytes()).is_err());
        }
        let rows = listing(
            root,
            br#"[{"name":"f","kind":"file","size":123},{"name":"d","kind":"folder"}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].size, Some(123));
        assert_eq!(rows[1].kind, Kind::Folder);
        assert_eq!(rows[1].path, Path::new("/d"));
    }

    #[test]
    fn virtual_mount_snapshot_never_includes_the_executable_and_revalidates_both_paths() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("local.zip");
        fs::write(&path, []).unwrap();
        let addon: Addon = serde_json::from_value(json!({
            "api": 1, "id": "zip-test", "kind": "archive",
            "program": "unused-helper", "extensions": ["zip"]
        }))
        .unwrap();
        let folder = reopen(addon.clone(), Some(path.clone()), Path::new("/sub")).unwrap();
        let saved = snapshot(&folder).unwrap();
        assert_eq!(
            saved,
            ("zip-test", Some(path.clone()), PathBuf::from("/sub"))
        );
        assert!(reopen(addon.clone(), None, Path::new("/sub")).is_err());
        assert!(reopen(addon.clone(), Some(path), Path::new("/../file")).is_err());
        assert!(reopen(addon, Some(temp.path().join("missing.zip")), Path::new("/")).is_err());
    }

    #[test]
    fn archive_mount_keeps_the_origin_and_owns_only_its_working_copy() {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("work.zip");
        fs::write(&copy, []).unwrap();
        let origin = Location {
            source: Arc::new(crate::LocalFiles),
            path: "/projects/original.zip".into(),
        };
        let addon = serde_json::from_value(json!({
            "api": 1, "id": "zip-test", "kind": "archive",
            "program": "unused-helper", "extensions": ["zip"]
        }))
        .unwrap();
        let root = open_archive(addon, origin.clone(), copy.clone(), Some(dir)).unwrap();
        let nested = root.at("/sub".into());
        drop(root);
        assert!(copy.exists());
        assert!(nested.source.archive_file().unwrap().same_location(&origin));
        assert_eq!(nested.host_folder().path, origin.path.parent().unwrap());
        drop(nested);
        assert!(!copy.exists());
    }

    #[test]
    fn archive_must_be_a_local_regular_file_of_a_supported_type() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("data.ZIP");
        fs::write(&file, []).unwrap();
        let provider: Addon = serde_json::from_value(
            serde_json::json!({"api":1, "id":"wcx-test","kind":"archive","adapter":"wcx"}),
        )
        .unwrap();
        assert!(open(provider.clone(), Some(file.clone())).is_ok());
        assert!(open(provider, Some(tmp.path().to_owned())).is_err());
        assert!(archive_path(&file, &["zip".into()]).is_ok());
        assert!(archive_path(&file, &["tar".into()]).is_err());
        assert!(archive_path(Path::new("not/absolute.zip"), &["zip".into()]).is_err());
        let dir = tmp.path().join("folder.zip");
        fs::create_dir(&dir).unwrap();
        assert!(archive_path(&dir, &["zip".into()]).is_err());
    }
}
