//! SFTP v3 policy ABI. All status codes on input are wire values, not Rust
//! enum layouts. Zero and unknown results cannot grant permission to write.

/// Key: SSH_FX_* code. Reply: portable error category, or zero for generic.
pub const STATUS: u32 = 0x100;
pub const UNEXPECTED_EOF: u64 = 1;
pub const NOT_FOUND: u64 = 2;
pub const PERMISSION_DENIED: u64 = 3;
pub const INVALID_DATA: u64 = 4;
pub const NOT_CONNECTED: u64 = 5;
pub const CONNECTION_LOST: u64 = 6;
pub const UNSUPPORTED: u64 = 7;

/// Bytes: raw value of the advertised copy-data extension. Reply: maximum
/// copy request size in bytes, or zero to use normal SFTP transfers.
pub const COPY_DATA: u32 = 0x101;
