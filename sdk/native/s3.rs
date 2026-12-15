//! S3 addressing, canonical URL and response policy. Zero is reserved for an
//! unrecognized operation, malformed input or unexpected response.

// Bytes: UTF-8 region and bucket names. Results select an endpoint family
// and the addressing styles available for that bucket.
pub const REGION: u32 = 0x100;
pub const BUCKET: u32 = 0x101;
pub const GLOBAL: u64 = 1;
pub const CHINA: u64 = 2;
pub const PATH_ONLY: u64 = 1;
pub const DNS_COMPATIBLE: u64 = 2;

/// Reference syntax for offline catalogs. A connection always uses its
/// installed provider, even if a saved profile passed this structural check.
pub fn standard_addressing(op: u32, value: &[u8]) -> u64 {
    match op {
        REGION
            if (1..=63).contains(&value.len())
                && value
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || *b == b'-') =>
        {
            if value.starts_with(b"cn-") {
                CHINA
            } else {
                GLOBAL
            }
        }
        BUCKET
            if (1..=255).contains(&value.len())
                && !value.split(|&b| b == b'.').any(|part| part.is_empty())
                && value
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(b)) =>
        {
            if value.iter().any(|b| b.is_ascii_uppercase() || *b == b'_') {
                PATH_ONLY
            } else {
                DNS_COMPATIBLE
            }
        }
        _ => 0,
    }
}

// Numeric: key=0 for ASCII 0..63, key=1 for ASCII 64..127. Set bits mean
// "send verbatim". The host percent-encodes all non-ASCII bytes.
pub const KEY_CHARS: u32 = 0x102;
pub const QUERY_CHARS: u32 = 0x103;

// Numeric: key is the HTTP status code. Bytes: a bounded S3 error body.
// Only a numeric operation may report SUCCESS.
pub const STATUS: u32 = 0x104;
pub const DELETE_STATUS: u32 = 0x105;
pub const RANGE_STATUS: u32 = 0x106;
pub const XML_ERROR: u32 = 0x107;
pub const SUCCESS: u64 = 1;
pub const DENIED: u64 = 2;
pub const MISSING: u64 = 3;
pub const UNSUPPORTED: u64 = 4;
pub const PRECONDITION: u64 = 5;
pub const TIMEOUT: u64 = 6;
pub const RANGE: u64 = 7;
pub const BUSY: u64 = 8;
pub const WRONG_REGION: u64 = 9;
pub const EXPIRED_TOKEN: u64 = 10;
pub const SIGNATURE: u64 = 11;
