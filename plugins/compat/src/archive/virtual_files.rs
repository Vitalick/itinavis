//! Shared read-only virtual paths, wire limits and temporary file handling.
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use serde_json::{Value, json};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    GetFileInformationByHandle,
};

use crate::common::{ansi, from_ansi, from_wide, wide};

pub(super) const READ_LIMIT: u64 = 64 * 1024 * 1024;
const LIST_LIMIT: usize = 8 * 1024 * 1024;
const PATH_LIMIT: usize = 4096;
pub(crate) const MAX_ROWS: usize = 100_000;

pub(crate) struct Request<'a> {
    pub path: &'a str,
    pub read: bool,
}

impl<'a> Request<'a> {
    pub fn parse(request: &'a Value) -> io::Result<Self> {
        let read = match request["op"].as_str() {
            Some("read") => true,
            Some("list") => false,
            _ => return Err(io::ErrorKind::Unsupported.into()),
        };
        let path = request["path"]
            .as_str()
            .ok_or(io::ErrorKind::InvalidInput)?;
        let relative = path.strip_prefix('/').ok_or(io::ErrorKind::InvalidInput)?;
        if path.len() > PATH_LIMIT
            || ((read || !relative.is_empty()) && !relative.split('/').all(valid_name))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Self { path, read })
    }
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':', '*', '?'])
        && !name.chars().any(char::is_control)
}

#[derive(Default)]
pub(crate) struct Listing {
    entries: BTreeMap<String, Option<u64>>,
    name_bytes: usize,
}

impl Listing {
    pub fn insert(&mut self, parent: &str, name: &str, size: Option<u64>) -> io::Result<()> {
        if let Some(previous) = self.entries.get(name) {
            // Archive subfolders can be implicit in many child paths.
            if size.is_none() && previous.is_none() {
                return Ok(());
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "ambiguous file name",
            ));
        }
        self.name_bytes += name.len();
        if self.entries.len() >= MAX_ROWS
            || self.name_bytes > LIST_LIMIT
            || parent.len() + usize::from(parent != "/") + name.len() > PATH_LIMIT
            || (self.entries.len() + 1) * parent.len() > 16 * 1024 * 1024
        {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.entries.insert(name.to_owned(), size);
        Ok(())
    }

    pub fn finish(self) -> io::Result<Vec<u8>> {
        let mut bytes = vec![b'['];
        for (name, size) in self.entries {
            if bytes.len() > 1 {
                bytes.push(b',');
            }
            let row = match size {
                Some(size) => json!({"name": name, "kind": "file", "size": size}),
                None => json!({"name": name, "kind": "folder"}),
            };
            serde_json::to_writer(&mut bytes, &row)?;
            if bytes.len() >= LIST_LIMIT {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
        }
        bytes.push(b']');
        Ok(bytes)
    }
}

/// A plugin can change its destination parameter. Only read the fixed path the
/// worker selected beforehand, with no symlink traversal or extra hard links.
pub(crate) fn read_output(path: &Path) -> io::Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file and output buffer remain valid throughout the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let metadata = file.metadata()?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || info.nNumberOfLinks != 1
        || !metadata.is_file()
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    check_size(metadata.len())?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(READ_LIMIT + 1).read_to_end(&mut bytes)?;
    check_size(bytes.len() as u64)?;
    Ok(bytes)
}

pub(crate) fn check_size(size: u64) -> io::Result<()> {
    if size > READ_LIMIT {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(())
}

/// Each set of exports must use the same character width throughout a request.
pub(crate) trait Unit: Copy + Default + Eq {
    const WIDE: bool;
    fn encode(name: &str) -> io::Result<Vec<Self>>;
    fn decode(name: &[Self]) -> io::Result<String>;

    fn symbol(ansi: &'static [u8], wide: &'static [u8]) -> &'static [u8] {
        if Self::WIDE { wide } else { ansi }
    }

    fn path(name: &str) -> io::Result<Vec<Self>> {
        let mut units = Self::encode(name)?;
        if units.len() > if Self::WIDE { 1024 } else { 260 } {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "path exceeds plugin buffer",
            ));
        }
        // Some APIs (notably FsGetFile) may modify a supplied path in place.
        units.resize(1024, Self::default());
        Ok(units)
    }

    fn name(buffer: &[Self]) -> io::Result<String> {
        if !buffer.contains(&Self::default()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Self::decode(buffer)
    }
}

impl Unit for u16 {
    const WIDE: bool = true;
    fn encode(name: &str) -> io::Result<Vec<Self>> {
        wide(name)
    }
    fn decode(name: &[Self]) -> io::Result<String> {
        from_wide(name)
    }
}

impl Unit for u8 {
    const WIDE: bool = false;
    fn encode(name: &str) -> io::Result<Vec<Self>> {
        ansi(name)
    }
    fn decode(name: &[Self]) -> io::Result<String> {
        from_ansi(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_paths_before_calling_plugins() {
        for path in [
            "",
            "/",
            "//server",
            "/a:b",
            "/../file",
            "/dir/../x",
            "/. /file",
            "/a\\file",
            "/x\0",
            "/x*",
            "/foo//bar",
        ] {
            assert!(
                Request::parse(&json!({"op":"read","path":path})).is_err(),
                "{path:?}"
            );
        }
        assert!(Request::parse(&json!({"op":"delete","path":"/file"})).is_err());
        assert!(u16::path(&"a".repeat(1024)).is_err());
        assert!(u8::path(&"a".repeat(260)).is_err());
    }

    #[test]
    fn read_output_rejects_an_aliased_or_oversized_file() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original");
        let output = dir.path().join("output");
        std::fs::write(&original, b"secret").unwrap();
        std::fs::hard_link(&original, &output).unwrap();
        assert!(read_output(&output).is_err());
        std::fs::remove_file(&output).unwrap();
        std::fs::File::create(&output)
            .unwrap()
            .set_len(READ_LIMIT + 1)
            .unwrap();
        assert_eq!(
            read_output(&output).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge
        );
    }
}
