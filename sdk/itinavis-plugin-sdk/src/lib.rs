//! A single invocation of an interface, content, archive or filesystem provider.
pub use serde_json::{Value, json};
use std::io::{self, Read, Write};

pub fn run(handler: impl FnOnce(Value) -> io::Result<Vec<u8>>) -> io::Result<()> {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new("itinavis-plugin-v1")) {
        return Err(io::Error::other("expected an Itinavis v1 request"));
    }
    let mut buffer = Vec::new();
    io::stdin().lock().take(65537).read_to_end(&mut buffer)?;
    if buffer.len() > 65536 {
        return Err(io::Error::other("oversized request"));
    }
    let response = handler(serde_json::from_slice(&buffer)?)?;
    io::stdout().lock().write_all(&response)
}
