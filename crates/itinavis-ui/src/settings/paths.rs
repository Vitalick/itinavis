use std::path::Path;

#[cfg(not(windows))]
mod unix;
#[cfg(not(windows))]
use unix::Native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Native;

trait ProfilePaths {
    fn bookmark_key(path: &str) -> String;
    fn restorable(path: &Path) -> bool;
    fn valid_program(path: &str) -> bool;
}

pub(crate) fn bookmark_key(path: &str) -> String {
    Native::bookmark_key(path)
}

/// Paths in saved layouts and transfer jobs must round-trip through JSON.
pub(crate) fn saved_local_path(path: &Path) -> Option<&str> {
    if path.is_absolute() && Native::restorable(path) {
        path.to_str()
    } else {
        None
    }
}

pub(crate) fn valid_program_path(path: &str) -> bool {
    Path::new(path).file_name().is_some()
        && !path.contains(char::is_control)
        && path.trim() == path
        && Native::valid_program(path)
}

#[test]
fn relative_paths_are_not_session_targets_and_programs_keep_internal_spaces() {
    assert_eq!(saved_local_path(Path::new("folder")), None);
    assert!(valid_program_path("tools/my editor"));
    for invalid in ["", " ", " tools", "tools ", "tools\neditor"] {
        assert!(!valid_program_path(invalid));
    }
}
