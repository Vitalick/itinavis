//! A formatter receives UTF-8 bytes only. The host owns the original source
//! and decides whether to request its neighboring map. No file handles, paths
//! or network access are needed by the formatter.
use super::Text;
use std::ffi::c_void;

pub const SYMBOL: &[u8] = b"itinavis_web_v1\0";
pub const MAX_SOURCE: usize = 4 * 1024 * 1024;
pub const MAX_OUTPUT: usize = 8 * 1024 * 1024;
pub const MAX_MAP: usize = 8 * 1024 * 1024;
pub const MAX_FILES: usize = 4096;

#[repr(C)]
pub enum Item<'a> {
    Formatted(Text<'a>),
    /// Display name and embedded content. Never open the name as a path.
    Source(Text<'a>, Text<'a>),
    Error(Text<'a>),
}

#[repr(C)]
pub struct Sink {
    pub context: *mut c_void,
    pub emit: unsafe extern "C" fn(*mut c_void, Item<'_>) -> bool,
}

/// Source text, extension ("map" for a source map), result callback.
pub type Parse = unsafe extern "C" fn(Text<'_>, Text<'_>, Sink) -> bool;
