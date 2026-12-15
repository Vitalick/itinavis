//! CHOOSE receives packed channel classes. Other operations receive UTF-8
//! names via the byte interface. No credentials, source paths or document
//! buffers cross this boundary. Unknown values always yield zero.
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
