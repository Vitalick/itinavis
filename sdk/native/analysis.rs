//! Bounded treemap layout ABI. The host lends read-only, indexed access to its
//! existing snapshot. Only visible tiles cross the boundary, in rem units.
use std::ffi::c_void;

pub const LAYOUT_SYMBOL: &[u8] = b"itinavis_analysis_layout_v1\0";
pub const ROOT_ITEMS: usize = 24;
pub const MAX_TILES: usize = 256;
pub const MAX_DEPTH: u8 = 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub folder: usize,
    pub start: usize,
    pub bytes: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Entry(usize),
    Others(Region),
    Unknown(usize),
}

impl Target {
    pub fn id(self) -> usize {
        match self {
            Self::Entry(id) | Self::Unknown(id) => id,
            Self::Others(region) => region.folder,
        }
    }
}

#[repr(C)]
#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn inset(self) -> Option<Self> {
        // Leave the folder's label and a frame outside its children's hitboxes.
        let area = Self {
            x: self.x + 0.1875,
            y: self.y + 1.375,
            width: self.width - 0.375,
            height: self.height - 1.5625,
        };
        (area.width >= 2. && area.height >= 1.).then_some(area)
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Tile {
    pub target: Target,
    pub bytes: u64,
    pub rect: Rect,
    pub expanded: bool,
}

#[repr(C)]
#[derive(Default)]
pub struct Node {
    pub bytes: u64,
    pub unknown: u64,
    pub folder: bool,
}

#[repr(C)]
pub struct View {
    pub viewport: Region,
    pub width: f32,
    pub height: f32,
    pub depth: u8,
    pub context: *const c_void,
    pub node: unsafe extern "C" fn(*const c_void, usize) -> Node,
    /// Returns usize::MAX at the end of the filtered sibling list.
    pub child: unsafe extern "C" fn(*const c_void, usize, usize) -> usize,
}

/// Write consecutive initialized tiles into the host buffer and return their
/// count. Callbacks and the output buffer are valid only until return.
pub type Layout = unsafe extern "C" fn(View, *mut Tile, usize) -> usize;
