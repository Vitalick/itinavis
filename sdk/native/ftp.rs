//! FTP/FTPS policy operations. Unknown requests and malformed replies return zero.

// Numeric operation. The input is a three-digit server reply code.
pub const REPLY_CLASS: u32 = 0x100;
pub const UNSUPPORTED: u64 = 1;
pub const DENIED: u64 = 2;
pub const ABORTED: u64 = 3;

// Byte operations. The input is the final reply line. Only a nonzero port
// can be returned. No server-supplied host address crosses this interface.
pub const EPSV_PORT: u32 = 0x101;
pub const PASV_PORT: u32 = 0x102;
