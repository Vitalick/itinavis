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
        Ok(format!("{}\n{} bytes", file.display(), meta.len()).into_bytes())
    })
}
