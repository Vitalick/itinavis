use super::{Path, PathBuf, ShellPaths};
use crate::terminal::{absolute, change_dir};

pub(super) struct UnixPaths;

impl ShellPaths for UnixPaths {
    fn network_path(path: &Path) -> bool {
        path.as_os_str().as_encoded_bytes().starts_with(b"//")
    }

    fn reported_path(path: &str) -> Option<PathBuf> {
        absolute(path)
    }

    fn posix_change_dir(path: &Path) -> Option<Vec<u8>> {
        change_dir(path)
    }
}
