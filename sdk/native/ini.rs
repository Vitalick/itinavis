//! Bounded INI profile import protocol. Only the host opens user files.
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
pub const SYMBOL: &[u8] = b"itinavis_ini_v1\0";
pub const MAX_REPLY: usize = 16 * 1024 * 1024;
pub type Sink = unsafe extern "C" fn(*mut c_void, *const u8, usize) -> bool;
pub type Decode =
    unsafe extern "C" fn(*const u8, usize, u8, u32, u32, u16, *mut c_void, Sink) -> bool;
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tab {
    pub path: String,
    pub title: String,
    pub filter: String,
    pub active: bool,
    pub pinned: bool,
    pub locked: bool,
    pub brief: Option<bool>,
    pub tree: bool,
    pub sort: Vec<(String, bool)>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    Flag(String, bool),
    Color(String, Option<u32>),
    Font(String),
    Size(u16),
    Weight(u16),
    Widths(Vec<(String, u16)>),
    Set(String, Vec<(String, Option<u16>)>),
    View(usize, bool),
    Tree(usize),
    ColumnView(usize, String),
    Sort(usize, Vec<(String, bool)>),
    Tabs(usize, Vec<Tab>),
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Setting {
    pub section: String,
    pub key: String,
    pub change: Change,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    Unknown,
    Invalid,
    Partial,
    Ignored,
    Resolution,
    Redirect,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub section: String,
    pub key: String,
    pub reason: Reason,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Profile {
    pub encoding: String,
    pub settings: Vec<Setting>,
    pub notes: Vec<Note>,
    pub redirects: Vec<(String, String)>,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum Charset {
    #[default]
    Auto,
    Utf8,
    Cyrillic,
    Western,
    Utf16LE,
    Utf16BE,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Display {
    pub resolution: (u32, u32),
    pub dpi: u16,
}
pub const MAX_BYTES: u64 = 4 * 1024 * 1024;
