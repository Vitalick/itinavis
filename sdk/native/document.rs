//! Document ABI v1. The source and emitted strings are borrowed for a single
//! synchronous call. The receiving side owns any copies it retains.
use std::{ffi::c_void, marker::PhantomData};

#[path = "document/grid.rs"]
pub mod grid;
#[path = "document/table.rs"]
pub mod table;
#[path = "document/web.rs"]
pub mod web;

/// Optional preferences for readers that emit headings. The host can still
/// show the outline for readers which only implement the original document ABI.
pub const OUTLINE_SYMBOL: &[u8] = b"itinavis_outline_v1\0";
pub type OutlineOptions = extern "C" fn() -> Outline;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Outline {
    pub open: bool,
    pub line_numbers: bool,
}

pub const SYMBOL: &[u8] = b"itinavis_document_v1\0";
pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_ROWS: usize = 8192;
pub const MAX_DEPTH: usize = 48;
pub const MAX_PATH: usize = 2048;
pub const MAX_LINKS: usize = 32;

/// Owned by one side at a time. Never passed by pointer across the ABI.
#[derive(Debug, Default)]
pub struct Row {
    pub title: String,
    pub text: String,
    pub path: String,
    pub line: usize,
    pub end_line: Option<usize>,
    pub depth: usize,
    pub children: usize,
    pub style: Style,
    pub links: Vec<(String, String)>,
    pub grid: Option<Box<grid::Grid>>,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Style {
    #[default]
    Value,
    Group,
    Heading(u8),
    Quote,
    Code,
    Table,
    Paragraph,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Text<'a> {
    data: *const u8,
    len: usize,
    borrow: PhantomData<&'a str>,
}

impl<'a> From<&'a str> for Text<'a> {
    fn from(s: &'a str) -> Self {
        Self {
            data: s.as_ptr(),
            len: s.len(),
            borrow: PhantomData,
        }
    }
}

impl<'a> Text<'a> {
    /// # Safety
    /// The provider must supply readable memory for the entire callback.
    pub unsafe fn read(self, limit: usize) -> Option<&'a str> {
        if self.data.is_null() || self.len > limit || self.len > isize::MAX as usize {
            return None;
        }
        // SAFETY: the provider lends this bounded slice for the callback.
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(self.data, self.len) }).ok()
    }
}

#[repr(C)]
pub enum Item<'a> {
    Row {
        title: Text<'a>,
        text: Text<'a>,
        path: Text<'a>,
        line: usize,
        /// Zero when the row has no explicit end line.
        end_line: usize,
        depth: usize,
        children: usize,
        style: Style,
    },
    /// A link belongs to the most recently emitted row.
    Link(Text<'a>, Text<'a>),
    Error(Text<'a>),
}

#[repr(C)]
pub struct Sink {
    pub context: *mut c_void,
    pub emit: unsafe extern "C" fn(*mut c_void, Item<'_>) -> bool,
}

/// False rejects the entire document. Stop when the sink returns false.
pub type Parse = unsafe extern "C" fn(*const u8, usize, Sink) -> bool;
