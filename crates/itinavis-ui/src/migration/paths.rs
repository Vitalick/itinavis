use std::{
    fs,
    path::{Component, Path},
};

#[cfg(not(windows))]
mod unix;
#[cfg(not(windows))]
use unix::Native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Native;

trait ImportPaths {
    fn suggested() -> String {
        String::new()
    }
    fn local_root(path: &Path) -> bool;
    fn directory(meta: &fs::Metadata) -> bool;
}

pub(super) fn suggested() -> String {
    Native::suggested()
}

// Even explicit opening excludes network paths and links, including
// intermediate directories. Check ancestors from the root down.
pub(super) fn available(path: &Path) -> bool {
    path.is_absolute()
        && !path.components().any(|c| matches!(c, Component::ParentDir))
        && Native::local_root(path)
        && path
            .ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .all(|p| fs::symlink_metadata(p).is_ok_and(|m| Native::directory(&m)))
}

#[cfg(test)]
#[test]
fn explicit_open_never_uses_network_or_relative_paths() {
    for s in [
        r"\\example\files",
        r"\\?\C:\",
        r"..\here",
        "sftp://host/files",
        "",
    ] {
        assert!(!available(Path::new(s)));
    }
    let dir = crate::tests::unlinked_tempdir();
    assert!(available(dir.path()));
    assert!(!available(&dir.path().join("missing")));
}
