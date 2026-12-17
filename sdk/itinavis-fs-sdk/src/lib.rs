//! Synchronous ABI for native filesystem providers. Only UTF-8 metadata,
//! opaque integer handles and borrowed byte buffers cross the module boundary.
//! The caller owns all buffers. A provider must never retain a call or callback.
mod client;
mod provider;
use itinavis_files::{
    Entry, EntryMetadata, FileSource, FolderSummary, Kind, Listing, Location, Publication,
    ScanFailure, ServerResult, TextMatches, TreeListing, TreeUpdate,
    versions::{History, Revision, VersionStore},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    ffi::{OsStr, OsString, c_void},
    io::{self, ErrorKind, Read},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::Arc,
};

pub use client::{Client, Handle, location};
#[doc(hidden)]
pub use provider::dispatch;
pub use provider::{Reply, get, release, store};

const EXTENSION: u32 = 1;
const FILE: u32 = 2;
const READ: u32 = 3;
const RELEASE: u32 = 4;
const CALLBACK_FAILED: usize = usize::MAX;
type Invoke = unsafe extern "C" fn(*mut Call) -> u32;

/// ABI v1. The invocation thread may call back synchronously, one callback
/// at a time. Return 0 on success or an error code with a UTF-8 diagnostic.
#[repr(C)]
pub struct Call {
    operation: u32,
    handle: u64,
    request: *const u8,
    length: usize,
    buffer: *mut u8,
    capacity: usize,
    context: *mut c_void,
    reply: unsafe extern "C" fn(*mut c_void, *const u8, usize),
    read: unsafe extern "C" fn(*mut c_void, *mut u8, usize) -> usize,
    progress: unsafe extern "C" fn(*mut c_void, u64) -> bool,
    result: u64,
}

/// Export one entry point. An optional provider-specific callback handles
/// connection creation, account browsing and other non-filesystem requests.
#[macro_export]
macro_rules! export_filesystem {
    () => {
        $crate::export_filesystem!(|_, _| Err(std::io::ErrorKind::Unsupported.into()));
    };
    ($handler:expr) => {
        /// # Safety
        /// The caller supplies one valid filesystem ABI v1 call, including
        /// live, non-aliasing buffers and callbacks until this function returns.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn itinavis_fs_v1(call: *mut $crate::Call) -> u32 {
            // SAFETY: the exported entry point has the same contract as dispatch.
            unsafe { $crate::dispatch(call, $handler) }
        }
    };
}

// Fixed wire codes, independent of the Rust enum discriminants.
const ERRORS: &[ErrorKind] = {
    use ErrorKind::*;
    &[
        Other,
        NotFound,
        PermissionDenied,
        ConnectionRefused,
        ConnectionReset,
        HostUnreachable,
        NetworkUnreachable,
        ConnectionAborted,
        NotConnected,
        AddrInUse,
        AddrNotAvailable,
        NetworkDown,
        BrokenPipe,
        AlreadyExists,
        WouldBlock,
        NotADirectory,
        IsADirectory,
        DirectoryNotEmpty,
        ReadOnlyFilesystem,
        StaleNetworkFileHandle,
        InvalidInput,
        InvalidData,
        TimedOut,
        WriteZero,
        StorageFull,
        NotSeekable,
        QuotaExceeded,
        FileTooLarge,
        ResourceBusy,
        ExecutableFileBusy,
        Deadlock,
        CrossesDevices,
        TooManyLinks,
        InvalidFilename,
        ArgumentListTooLong,
        Interrupted,
        Unsupported,
        UnexpectedEof,
        OutOfMemory,
    ]
};

fn invalid() -> io::Error {
    io::Error::new(ErrorKind::InvalidData, "Invalid filesystem plugin response")
}

#[derive(Serialize, Deserialize)]
struct Descriptor {
    path: PathBuf,
    endpoint: Option<(String, u16)>,
    publication: Publication,
    elevated: bool,
    virtual_directories: bool,
    versions: bool,
    recycle: bool,
    #[serde(default)]
    checked_page: bool,
    #[serde(default)]
    tree_updates: bool,
    #[serde(default)]
    search_text: bool,
    #[serde(default)]
    du_summary: bool,
    #[serde(default)]
    scan_diagnostics: bool,
}

#[derive(Serialize, Deserialize)]
enum Request {
    Describe,
    Resolve(String),
    Storage(PathBuf),
    Display(PathBuf),
    Name(PathBuf),
    Child(PathBuf, String),
    List(PathBuf),
    Page(PathBuf, Option<String>),
    CheckedPage(PathBuf, Option<String>),
    Finish(Vec<Entry>),
    Tree(PathBuf),
    Flat(PathBuf),
    FlatObserved(PathBuf),
    DuSummary(PathBuf),
    ProbeDu(PathBuf),
    ProbeTree(PathBuf, Option<u32>, bool),
    ProbeText(PathBuf, Vec<PathBuf>, String, bool),
    SearchText(PathBuf, Vec<PathBuf>, String, bool),
    Link(PathBuf),
    Info(PathBuf),
    Identity(PathBuf),
    SetInfo(PathBuf, EntryMetadata, bool, bool),
    Copy(PathBuf, PathBuf, Option<u128>),
    SessionCopy(u64, PathBuf, PathBuf),
    Open(PathBuf),
    OpenChecked(PathBuf, Option<u128>),
    Preview(PathBuf, u64),
    Write(PathBuf),
    Publish(PathBuf, Option<u128>),
    Mkdir(PathBuf),
    Rename(PathBuf, PathBuf),
    Replace(PathBuf, PathBuf),
    Remove(PathBuf, Kind),
    RemoveChecked(PathBuf, Kind, Option<u128>),
    Recycle(PathBuf),
    History(PathBuf, Option<String>),
    Revision(PathBuf, Revision, Option<u64>),
    Properties(PathBuf, Revision),
    Tags(PathBuf, Revision),
    Restore(PathBuf, Revision, Revision),
}
