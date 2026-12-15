//! A single invocation of an interface, content, archive or filesystem provider.
pub use serde_json::{Value, json};
use std::io::{self, Read, Write};

/// Read this plugin's validated preferences. Unconfigured and older hosts
/// supply an empty object. Never use these fields for passwords or tokens.
pub fn settings() -> io::Result<Value> {
    let Some(raw) = std::env::var_os("ITINAVIS_PLUGIN_SETTINGS") else {
        return Ok(json!({}));
    };
    let raw = raw.to_str().ok_or(io::ErrorKind::InvalidData)?;
    if raw.len() > 65536 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let value: Value = serde_json::from_str(raw)?;
    if !value.is_object() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(value)
}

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
