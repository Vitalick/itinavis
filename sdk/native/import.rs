//! CHOOSE receives packed channel classes. The numeric policy calls accept
//! UTF-8 names. The dedicated XML entry point borrows the raw export only
//! for the duration of a synchronous call and returns vetted settings.
use std::ffi::c_void;

pub const XML_SYMBOL: &[u8] = b"itinavis_import_xml_v1\0";
/// Optional ReadXml entry point including saved command templates.
pub const XML_COMMANDS_SYMBOL: &[u8] = b"itinavis_import_xml_v2\0";
pub const MAX_COMMANDS: usize = 2000;
pub const XML_LIMIT: usize = 32 * 1024 * 1024;
pub const RESULT_LIMIT: usize = 64 * 1024 * 1024;
pub const MAX_SESSIONS: usize = 4096;
pub const SUCCESS: u32 = 0;
pub const INVALID_XML: u32 = 1;
pub const INVALID_GROUP: u32 = 2;

/// The plugin calls this function once on success. Its output buffer is
/// borrowed until the callback returns. Never transfer heap ownership.
pub type ResultSink = unsafe extern "C" fn(*mut c_void, *const u8, usize) -> u32;
pub type ReadXml = unsafe extern "C" fn(*const u8, usize, *mut c_void, ResultSink) -> u32;

pub const FORMAT: u32 = 0x100;
pub const PROTOCOL: u32 = 0x101;
pub const CHOOSE: u32 = 0x102;
pub const COLOR: u32 = 0x103;
pub const AUTH: u32 = 0x104;
pub const HANDLED: u32 = 0x105;
pub const FAMILY: u32 = 0x106;
pub const COMPRESSION: u32 = 0x107;
pub const VERSION: &str = "itinavis-import-v1";

// PROTOCOL classifies a single name. CHOOSE combines both
// channel classes and may flag a transfer protocol needing manual review.
pub const SSH: u64 = 1;
pub const SFTP: u64 = 2;
pub const FTP: u64 = 3;
pub const FTPS: u64 = 4;
pub const S3: u64 = 5;
pub const LOCAL: u64 = 6;
pub const NONE: u64 = 7;
pub const REVIEW_TRANSFER: u64 = 1 << 8;

pub const fn pair(terminal: u64, transfer: u64) -> u64 {
    terminal & 0xff | (transfer & 0xff) << 8
}

pub const fn channels(value: u64) -> (u64, u64) {
    (value & 0xff, (value >> 8) & 0xff)
}
