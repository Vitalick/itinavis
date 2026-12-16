//! Synchronous S3 operations for background file workers.
//!
//! Keys are exact UTF-8 strings. Do not normalize paths, trim slashes, decode
//! percent signs or join a user-provided key to a local filesystem path.

// Unit tests run as the host. Native builds call the loader's callbacks.
#[cfg(test)]
use itinavis_plugins as host;
#[cfg(not(test))]
use itinavis_plugins::client as host;

mod auth;
mod buckets;
mod object;
mod transport;
mod versions;
mod write;

use std::io::{self, ErrorKind};
use std::time::SystemTime;

pub use auth::Credentials;
pub use buckets::BucketBrowser;
pub use transport::Client;
pub use versions::{Version, VersionPage};

#[path = "../../../sdk/native/s3.rs"]
pub mod abi;
#[path = "../../../sdk/native/s3_config.rs"]
mod config;
pub use config::{Bucket, BucketPage, Config};

/// A returned entity tag retains its HTTP quotes. It is not necessarily a hash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Object {
    pub key: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub etag: String,
    pub version_id: Option<String>,
    pub storage_class: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub objects: Vec<Object>,
    pub prefixes: Vec<String>,
    /// Opaque token for the same prefix and recursive flag only.
    pub next: Option<String>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, message)
}

fn malformed(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

fn validate_key(key: &str) -> io::Result<()> {
    if key.is_empty() || key.len() > 1024 {
        Err(invalid("S3 keys must contain 1 to 1024 UTF-8 bytes"))
    } else {
        Ok(())
    }
}

fn validate_etag(tag: &str) -> io::Result<()> {
    if tag.len() < 3
        || !tag.starts_with('"')
        || !tag.ends_with('"')
        || tag[1..tag.len() - 1].contains('"')
        || tag.bytes().any(|b| !(0x21..=0x7e).contains(&b))
    {
        Err(invalid("S3 requires a single quoted entity tag"))
    } else {
        Ok(())
    }
}
