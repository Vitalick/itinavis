//! A flat grid has its own entry point so document v1 providers and hosts
//! never exchange unknown enum variants. Strings are borrowed synchronously.
use super::Text;
use std::ffi::c_void;

pub const SYMBOL: &[u8] = b"itinavis_table_v1\0";
pub const MAX_COLUMNS: usize = 128;
pub const MAX_WIDTH: usize = 64;

#[repr(C)]
pub enum Item<'a> {
    /// Name of the detected format, e.g. CSV.
    Format(Text<'a>),
    /// All column captions come before the first row. Width in character cells.
    Column(Text<'a>, usize),
    /// Inclusive 1-based position in the original source.
    Row(usize, usize),
    /// Emit from left to right. Missing trailing cells are empty.
    Cell(Text<'a>),
    Error(Text<'a>),
}

#[repr(C)]
pub struct Sink {
    pub context: *mut c_void,
    pub emit: unsafe extern "C" fn(*mut c_void, Item<'_>) -> bool,
}

/// Supply source, extension without the dot, truncation flag and sink.
/// A false callback stops processing and invalidates the whole result.
pub type Parse = unsafe extern "C" fn(Text<'_>, Text<'_>, bool, Sink) -> bool;
