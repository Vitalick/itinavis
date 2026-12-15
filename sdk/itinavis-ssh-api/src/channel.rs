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
