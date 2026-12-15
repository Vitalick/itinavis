//! ZIP reader for the Itinavis archive extension protocol. No extraction to disk.
use itinavis_plugin_sdk::{Value, json, run};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek},
    path::Path,
};
use zip::ZipArchive;

const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_LIST: usize = 8 * 1024 * 1024;

fn safe(name: &str) -> bool {
    name.len() < 4096
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn list<R: Read + Seek>(zip: &mut ZipArchive<R>, folder: &str) -> io::Result<Vec<u8>> {
    let prefix = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    let mut found = folder.is_empty();
    let mut children = BTreeMap::new();
    for index in 0..zip.len() {
        let item = zip.by_index_raw(index)?;
        if item.is_symlink() || item.encrypted() {
            continue;
        }
        let name = item.name().strip_suffix('/').unwrap_or(item.name());
        if !safe(name) {
            continue;
        }
        if item.is_dir() && name == folder {
            found = true;
            continue;
        }
        let Some(tail) = name.strip_prefix(&prefix) else {
            continue;
        };
        found = true;
        // A ZIP may omit directory entries entirely.
        let (child, size) = match tail.split_once('/') {
            Some((head, _)) => (head, None),
            None => (tail, item.is_file().then(|| item.size())),
        };
        if let Some(previous) = children.insert(child.to_owned(), size)
            && previous != size
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if children.len() > 100_000 {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
    }
    if !found {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut data = vec![b'['];
    for (name, size) in children {
        if data.len() > 1 {
            data.push(b',');
        }
        let row = match size {
            Some(size) => json!({"name":name,"kind":"file","size":size}),
            None => json!({"name":name,"kind":"folder"}),
        };
        data.extend_from_slice(row.to_string().as_bytes());
        if data.len() >= MAX_LIST {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
    }
    data.push(b']');
    Ok(data)
}

fn respond<R: Read + Seek>(zip: &mut ZipArchive<R>, request: &Value) -> io::Result<Vec<u8>> {
    let name = request["path"]
        .as_str()
        .and_then(|path| path.strip_prefix('/'))
        .ok_or(io::ErrorKind::InvalidInput)?;
    if !name.is_empty() && !safe(name) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    match request["op"].as_str() {
        Some("list") => list(zip, name),
        Some("read") if !name.is_empty() => {
            let item = zip.by_name(name)?;
            if !item.is_file() || item.encrypted() || item.name() != name {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let size = item.size();
            if size > MAX_FILE {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            let mut data = Vec::new();
            item.take(size + 1).read_to_end(&mut data)?;
            if data.len() as u64 != size {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(data)
        }
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

fn main() -> io::Result<()> {
    run(|request| {
        let archive = Path::new(
            request["archive"]
                .as_str()
                .ok_or(io::ErrorKind::InvalidInput)?,
        );
        if !archive.is_absolute() || !archive.symlink_metadata()?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut zip = ZipArchive::new(File::open(archive)?)?;
        respond(&mut zip, &request)
    })
}

#[test]
fn nested_files_are_read_in_memory_and_links_are_never_followed() {
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    writer.start_file("nested/raw.bin", options).unwrap();
    writer.write_all(&[0, 255]).unwrap();
    writer.add_directory("empty/", options).unwrap();
    writer.add_symlink("link", "../outside", options).unwrap();
    let mut zip = ZipArchive::new(writer.finish().unwrap()).unwrap();
    let mut request = |op, path| respond(&mut zip, &json!({"op":op,"path":path}));
    let root = String::from_utf8(request("list", "/").unwrap())
        .unwrap()
        .parse::<Value>()
        .unwrap();
    assert_eq!(
        root,
        json!([{"name":"empty","kind":"folder"},{"name":"nested","kind":"folder"}])
    );
    assert_eq!(request("read", "/nested/raw.bin").unwrap(), &[0, 255]);
    assert_eq!(request("list", "/empty").unwrap(), b"[]");
    for path in [
        "/link",
        "/../file",
        "//root",
        "/c:/windows",
        "/nested\\raw.bin",
    ] {
        assert!(request("read", path).is_err());
    }
}
