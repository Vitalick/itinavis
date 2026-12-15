//! ABI between SSH (authenticated byte streams) and SFTP (the file protocol).
//! Handles are private to the producing library. No Rust future, task context
//! or allocator crosses the boundary. All operations run on the calling thread.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Stream {
    pub id: u64,
    pub endpoint: (String, u16),
    pub elevated: bool,
    pub password: bool,
}

pub const READ: u32 = 1;
pub const WRITE: u32 = 2;
pub const FLUSH: u32 = 3;
pub const SHUTDOWN: u32 = 4;
pub const PENDING: usize = usize::MAX;
pub const FAILED: usize = usize::MAX - 1;

/// The receiving poll consumes exactly one notification token. It can wake
/// the task repeatedly (false) and must eventually release it once (true).
#[repr(C)]
pub struct Notification {
    pub token: u64,
    pub notify: extern "C" fn(u64, bool),
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Channels {
    pub poll: unsafe extern "C" fn(u64, u32, *mut u8, usize, Notification) -> usize,
    pub same: extern "C" fn(u64, u64) -> bool,
    pub copy: extern "C" fn(u64) -> u64,
    pub release: extern "C" fn(u64),
}
pub type Export = extern "C" fn() -> Channels;
pub type Bind = unsafe extern "C" fn(Channels);

/// Optional sibling ABI, independent of the original stream table. A tree
/// request accepts only a UTF-8 absolute path on an ordinary SFTP channel.
/// The emitter receives NUL-delimited type, bytes, mtime and relative path.
/// Empty chunks poll for cancellation. A false return invalidates the entire
/// result. Neither side may retain pointers or invoke callbacks after return.
pub const TREE_LIMIT: usize = 64 << 20;
pub const TREE_PATH_LIMIT: usize = 4096;
pub type Tree = unsafe extern "C" fn(u64, *const u8, usize, TreeSink) -> bool;
pub type BindTree = unsafe extern "C" fn(Tree);

#[repr(C)]
pub struct TreeSink {
    pub context: *mut std::ffi::c_void,
    /// Synchronous, serialized calls on the requesting thread.
    pub write: unsafe extern "C" fn(*mut std::ffi::c_void, *const u8, usize) -> bool,
}
