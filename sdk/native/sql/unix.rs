use super::{DatabasePath, Failure, NativePath};
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};

impl DatabasePath for NativePath {
    fn encode(path: &Path) -> Result<&[u8], Failure> {
        Ok(path.as_os_str().as_bytes())
    }

    fn decode(bytes: &[u8]) -> Result<&Path, Failure> {
        Ok(Path::new(OsStr::from_bytes(bytes)))
    }
}
