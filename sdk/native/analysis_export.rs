//! Synchronous directory inventory ABI. The module either runs a configured
//! helper or imports its existing CSV. The host builds the only snapshot
//! directly from the ordered stream of rows.
use std::{
    borrow::Cow,
    ffi::c_void,
    io,
    path::{Path, PathBuf},
};

#[cfg(not(windows))]
#[path = "analysis_export/portable.rs"]
mod portable;
#[cfg(windows)]
#[path = "analysis_export/windows.rs"]
mod windows;

struct NativePath;

trait ExportPath {
    fn encode(path: &Path) -> Cow<'_, [u8]>;
    fn decode(bytes: &[u8]) -> io::Result<PathBuf>;
}

/// Encode native file names for the synchronous inventory request.
pub fn encode_path(path: &Path) -> Cow<'_, [u8]> {
    NativePath::encode(path)
}

pub fn decode_path(bytes: &[u8]) -> io::Result<PathBuf> {
    NativePath::decode(bytes)
}

#[test]
fn export_path_preserves_names_outside_ascii() {
    let path = Path::new("Данные/資料 𐐀.csv");
    assert_eq!(decode_path(&encode_path(path)).unwrap(), path);
}

pub const EXPORT_SYMBOL: &[u8] = b"itinavis_analysis_export_v1\0";

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Bytes {
    pub data: *const u8,
    pub len: usize,
}

impl From<&[u8]> for Bytes {
    fn from(data: &[u8]) -> Self {
        Self {
            data: data.as_ptr(),
            len: data.len(),
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub struct Summary {
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    pub skipped: u64,
}

#[repr(C)]
pub enum Source {
    Program(Bytes),
    Inventory(Bytes, Summary),
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    Other,
}

#[repr(C)]
pub enum Event {
    Poll,
    Progress(Summary),
    /// UTF-8 path and message, borrowed for this callback only.
    Issue(Bytes, Bytes),
    /// UTF-8 relative name, in parent-first order. The root has an empty name.
    Row(Bytes, Kind, u64, bool),
    Error(Bytes),
}

#[repr(C)]
pub enum Status {
    Success,
    Unsupported,
    Cancelled,
    InvalidData,
    InvalidInput,
    Os(i32),
    Failed,
}

#[repr(C)]
pub struct Request {
    /// Input paths use UTF-16LE on Windows and filesystem bytes on Unix.
    pub source: Source,
    pub requested: Bytes,
    pub canonical: Bytes,
    pub context: *mut c_void,
    /// False requests cancellation. Events are serial and synchronous.
    pub emit: unsafe extern "C" fn(*mut c_void, Event) -> bool,
}

pub type Export = unsafe extern "C" fn(Request) -> Status;

/// Optional companion for a configured size-map helper. The extra bytes are
/// the helper's own UTF-8 settings object and live only for this invocation.
pub const CONFIGURED_SYMBOL: &[u8] = b"itinavis_analysis_export_v2\0";
pub type ConfiguredExport = unsafe extern "C" fn(Request, Bytes) -> Status;
