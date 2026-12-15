//! An interface plugin handling a menu command, also usable as a content inspector.
use itinavis_plugin_sdk::run;
use std::{io, path::Path};

fn main() -> io::Result<()> {
    run(|input| {
        if !matches!(input["op"].as_str(), Some("menu" | "content")) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let Some(path) = input["path"].as_str() else {
            return Ok(b"Select a local file.".to_vec());
        };
        let file = Path::new(path);
        let meta = file.symlink_metadata()?;
        if !file.is_absolute() || !meta.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let settings = itinavis_plugin_sdk::settings()?;
        let label = settings["prefix"].as_str().unwrap_or("");
        let shown = if settings["file_name_only"].as_bool().unwrap_or(false) {
            file.file_name().unwrap_or_default().to_string_lossy()
        } else {
            file.to_string_lossy()
        };
        let size = match settings["units"].as_str() {
            Some("kib") => format!("{:.1} KiB", meta.len() as f64 / 1024.0),
            _ => format!("{} bytes", meta.len()),
        };
        Ok(format!("{label}{shown}\n{size}").into_bytes())
    })
}
