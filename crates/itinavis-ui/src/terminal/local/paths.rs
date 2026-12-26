//! Only validated locations may follow a local terminal into a file pane.
use std::path::{Path, PathBuf};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix::UnixPaths as Platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::WindowsPaths as Platform;

trait ShellPaths {
    fn network_path(path: &Path) -> bool;
    fn reported_path(path: &str) -> Option<PathBuf>;
    fn posix_change_dir(path: &Path) -> Option<Vec<u8>>;

    fn query_path(path: &str) -> Option<PathBuf> {
        reported_path(path)
    }

    fn powershell_path(path: &str) -> Option<PathBuf> {
        reported_path(path)
    }

    fn wsl_path(_: &str) -> Option<PathBuf> {
        None
    }
}

pub(crate) fn network_path(path: &Path) -> bool {
    Platform::network_path(path)
}

pub(super) fn posix_change_dir(path: &Path) -> Option<Vec<u8>> {
    Platform::posix_change_dir(path)
}

pub(in crate::terminal) fn reported_path(path: &str) -> Option<PathBuf> {
    if path.chars().any(char::is_control)
        || path.split(['/', '\\']).any(|s| matches!(s, "." | ".."))
    {
        return None;
    }
    Platform::reported_path(path)
}

pub(in crate::terminal) fn query_path(path: &str) -> Option<PathBuf> {
    Platform::query_path(path)
}

pub(in crate::terminal) fn powershell_path(path: &str) -> Option<PathBuf> {
    Platform::powershell_path(path)
}

pub(in crate::terminal) fn wsl_path(path: &str) -> Option<PathBuf> {
    Platform::wsl_path(path)
}

#[test]
fn rejects_network_or_relative_reports() {
    for path in [
        "../fake",
        "//server/share",
        r"\\server\share",
        "C:/../etc",
        "/tmp/file\r",
    ] {
        assert!(reported_path(path).is_none());
        assert!(query_path(path).is_none());
    }
    #[cfg(windows)]
    let (report, query, expected) = ("/C:/work/a b", "/c/work/a b", r"C:\work\a b");
    #[cfg(unix)]
    let (report, query, expected) = ("/work/a b", "/work/a b", "/work/a b");
    assert_eq!(reported_path(report).as_deref(), Some(Path::new(expected)));
    assert_eq!(query_path(query).as_deref(), Some(Path::new(expected)));
    assert!(!network_path(Path::new(expected)));
}
