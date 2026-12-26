use super::{Cow, ExportPath, NativePath, Path, PathBuf, io};

impl ExportPath for NativePath {
    fn encode(path: &Path) -> Cow<'_, [u8]> {
        Cow::Borrowed(path.as_os_str().as_encoded_bytes())
    }

    fn decode(bytes: &[u8]) -> io::Result<PathBuf> {
        #[cfg(unix)]
        {
            use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
            Ok(OsStr::from_bytes(bytes).into())
        }
        #[cfg(not(unix))]
        Ok(std::str::from_utf8(bytes)
            .map_err(|_| io::ErrorKind::InvalidInput)?
            .into())
    }
}
