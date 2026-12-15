//! Optional inline tables for document readers. The original v1 sink still
//! receives readable rows. The extra callback describes byte ranges in the
//! preceding row, so no delimiter needs to be escaped or guessed by the host.
use super::Sink;
use std::ffi::c_void;

pub const SYMBOL: &[u8] = b"itinavis_document_grid_v1\0";
/// Page budget for formatted cells, including very wide single rows.
pub const PAGE_CELLS: usize = 3600;
pub type Emit = unsafe extern "C" fn(*mut c_void, Part) -> bool;
pub type Parse = unsafe extern "C" fn(*const u8, usize, Sink, Emit) -> bool;

#[derive(Debug)]
pub struct Grid {
    /// Index in the document, including the header row itself.
    pub header: usize,
    pub cells: Vec<Cell>,
}

#[derive(Debug)]
pub struct Cell {
    pub range: std::ops::Range<usize>,
    pub align: Align,
    pub marks: Vec<Mark>,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub start: usize,
    pub end: usize,
    pub flags: u8,
    /// One-based index into the row's validated web links. Zero means plain text.
    pub link: u8,
}

pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const STRIKE: u8 = 4;
pub const CODE: u8 = 8;

#[repr(C)]
pub enum Part {
    Cell {
        header: usize,
        start: usize,
        end: usize,
        align: Align,
    },
    Mark(Mark),
}
