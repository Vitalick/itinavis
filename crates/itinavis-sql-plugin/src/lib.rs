//! Native SQLite engine. A request never retains a host buffer or callback.
include!("../../../plugins/modules/sql.rs");

#[path = "../../../sdk/native/sql.rs"]
pub mod api;
mod query;
#[cfg(test)]
mod tests;

use api::{Failure, MAX_REPLY, MAX_SQL, Reply, Request, Response};
use std::{ffi::c_void, path::Path};

const _: api::Query = itinavis_sql_query_v1;

/// Run one bounded, read-only statement on the caller's background thread.
///
/// # Safety
/// The host supplies readable input buffers for the specified lengths and
/// callable, non-unwinding callbacks with live contexts until return. The
/// reply callback must copy the bytes before it returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_sql_query_v1(
    request: Request,
    context: *mut c_void,
    reply: Reply,
) {
    let output = std::panic::catch_unwind(|| {
        // SAFETY: the host guarantees the input lifetimes and callback pairing.
        let result = unsafe { execute(request) };
        serde_json::to_vec(&result)
    });
    if let Ok(Ok(bytes)) = output
        && bytes.len() <= MAX_REPLY
    {
        // SAFETY: context belongs to reply, and bytes is live until it returns.
        unsafe { reply(context, bytes.as_ptr(), bytes.len()) };
    }
}

unsafe fn execute(request: Request) -> Response {
    if request.sql_len > MAX_SQL {
        return Err(Failure::Limit);
    }
    if request.path.is_null() || request.path_len > isize::MAX as usize {
        return Err(Failure::File);
    }
    if request.sql.is_null() {
        return Err(Failure::OneQuery);
    }
    // SAFETY: buffers are borrowed for this call and checked for null and size.
    let path = unsafe { std::slice::from_raw_parts(request.path, request.path_len) };
    // SAFETY: the same contract covers the SQL buffer.
    let sql = unsafe { std::slice::from_raw_parts(request.sql, request.sql_len) };
    #[cfg(unix)]
    let path = Path::new(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(path));
    #[cfg(not(unix))]
    let path = Path::new(std::str::from_utf8(path).map_err(|_| Failure::File)?);
    let sql = std::str::from_utf8(sql).map_err(|_| Failure::OneQuery)?;
    let stop = query::Stop {
        context: request.cancel_context,
        cancelled: request.cancelled,
    };
    query::run(path, sql, request.limit, &stop)
}
