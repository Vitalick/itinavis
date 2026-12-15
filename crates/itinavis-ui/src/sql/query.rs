//! Host-side adapter. The engine is loaded only from an enabled SQL module.
use super::api::{Failure, MAX_REPLY, MAX_SQL, QUERY_SYMBOL, Query, Request, Response};
use itinavis_plugins::{Plugin, native_symbol};
use std::{
    ffi::c_void,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Default)]
pub(super) struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
}

unsafe extern "C" fn cancelled(context: usize) -> u8 {
    // SAFETY: the module echoes the host token synchronously. The Stop handle
    // remains alive until the call (including SQLite's progress handler) ends.
    let flag = unsafe { &*std::ptr::with_exposed_provenance::<AtomicBool>(context) };
    u8::from(flag.load(Ordering::Acquire))
}

unsafe extern "C" fn receive(context: *mut c_void, data: *const u8, len: usize) {
    if !data.is_null() && len <= MAX_REPLY {
        // SAFETY: the callback borrows the reply bytes for this invocation and
        // has exclusive access to the caller's output vector until it returns.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        let output = unsafe { &mut *context.cast::<Vec<u8>>() };
        if output.is_empty() && output.try_reserve_exact(len).is_ok() {
            output.extend_from_slice(bytes);
        }
    }
}

pub(super) fn run(path: &Path, sql: &str, limit: usize, stop: &Stop) -> Response {
    // SAFETY: the SDK defines this symbol as Query. The registry retains the
    // enabled native module for the lifetime of the process.
    let query =
        unsafe { native_symbol::<Query>(Plugin::Sql, QUERY_SYMBOL) }.ok_or(Failure::Unavailable)?;
    if sql.len() > MAX_SQL {
        return Err(Failure::Limit);
    }
    #[cfg(unix)]
    let path = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str());
    #[cfg(not(unix))]
    let path = path.to_str().ok_or(Failure::File)?.as_bytes();
    let request = Request {
        path: path.as_ptr(),
        path_len: path.len(),
        sql: sql.as_ptr(),
        sql_len: sql.len(),
        limit,
        cancel_context: Arc::as_ptr(&stop.0).expose_provenance(),
        cancelled,
    };
    let mut output = Vec::<u8>::new();
    // SAFETY: the path, statement, token and reply destination stay live for
    // the whole call. The module invokes both callbacks only synchronously.
    unsafe { query(request, std::ptr::from_mut(&mut output).cast(), receive) };
    serde_json::from_slice::<Response>(&output).unwrap_or(Err(Failure::Unavailable))
}
