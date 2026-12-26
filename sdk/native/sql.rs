//! SQLite query ABI v1. The host owns the inputs and callbacks until the
//! synchronous call returns. The module owns SQLite handles and the response.
//! Only the callback may read the response, which is a UTF-8 JSON result.

use std::{ffi::c_void, path::Path, time::Duration};

#[cfg(unix)]
#[path = "sql/unix.rs"]
mod unix;
#[cfg(not(unix))]
#[path = "sql/utf8.rs"]
mod utf8;

struct NativePath;

trait DatabasePath {
    fn encode(path: &Path) -> Result<&[u8], Failure>;
    fn decode(bytes: &[u8]) -> Result<&Path, Failure>;
}

/// Borrow a path for the synchronous SQL call, preserving native file names.
pub fn encode_path(path: &Path) -> Result<&[u8], Failure> {
    let bytes = NativePath::encode(path)?;
    debug_assert_eq!(decode_path(bytes), Ok(path));
    Ok(bytes)
}

pub fn decode_path(bytes: &[u8]) -> Result<&Path, Failure> {
    NativePath::decode(bytes)
}

pub const QUERY_SYMBOL: &[u8] = b"itinavis_sql_query_v1\0";
pub const LIMITS: [usize; 3] = [100, 500, 2000];
pub const MAX_SQL: usize = 64 * 1024;
// The table is limited to 4 MiB plus column names. Control characters are
// removed before encoding. Leave space for quotes, escaping and JSON framing.
pub const MAX_REPLY: usize = 12 * 1024 * 1024;

#[repr(C)]
pub struct Request {
    /// Local filesystem bytes on Unix, UTF-8 elsewhere.
    pub path: *const u8,
    pub path_len: usize,
    /// UTF-8 SQL without a trailing NUL.
    pub sql: *const u8,
    pub sql_len: usize,
    pub limit: usize,
    /// Context is opaque to the module. Return nonzero to interrupt the query.
    pub cancel_context: usize,
    pub cancelled: unsafe extern "C" fn(usize) -> u8,
}

pub type Reply = unsafe extern "C" fn(*mut c_void, *const u8, usize);
pub type Query = unsafe extern "C" fn(Request, *mut c_void, Reply);

// Both sides use their own copies of these types to encode or decode JSON.
// They are never exchanged as pointers or values across the ABI.
pub type Response = Result<Table, Failure>;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub limited: bool,
    pub elapsed: Duration,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Failure {
    Unavailable,
    File,
    Cancelled,
    TimedOut,
    OneQuery,
    Limit,
    Sql(String),
}
