use super::{DatabasePath, Failure, NativePath};
use std::path::Path;

impl DatabasePath for NativePath {
    fn encode(path: &Path) -> Result<&[u8], Failure> {
        Ok(path.to_str().ok_or(Failure::File)?.as_bytes())
    }

    fn decode(bytes: &[u8]) -> Result<&Path, Failure> {
        Ok(Path::new(
            std::str::from_utf8(bytes).map_err(|_| Failure::File)?,
        ))
    }
}
