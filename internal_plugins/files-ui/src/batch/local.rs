use std::{io, path::Path};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(super) use unix::Native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::Native;

pub(super) trait RenamePlatform {
    const FOLD_CASE: bool;
    fn name_length(value: &str) -> usize;
    fn accepts_editor(program: &Path) -> bool;
    fn editor_directory() -> io::Result<tempfile::TempDir>;
}

#[test]
fn editor_uses_an_empty_private_directory() {
    let dir = Native::editor_directory().unwrap();
    assert!(dir.path().read_dir().unwrap().next().is_none());
    assert!(Native::accepts_editor(Path::new("editor.exe")));
}
