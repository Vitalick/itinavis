use super::{BTreeSet, PathBuf, io};

#[cfg(not(windows))]
mod standard;
#[cfg(not(windows))]
use standard::Native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Native;

trait LocalNames {
    fn validate(paths: &BTreeSet<&PathBuf>) -> io::Result<()>;
}

pub(super) fn validate(paths: &BTreeSet<&PathBuf>) -> io::Result<()> {
    Native::validate(paths)
}

#[test]
fn comparing_distinct_names_preserves_the_original_paths() {
    let a = PathBuf::from("a/item");
    let b = PathBuf::from("b/item");
    validate(&BTreeSet::from([&a, &b])).unwrap();
}

#[cfg(windows)]
#[test]
fn local_sync_rejects_case_collisions() {
    let a = PathBuf::from("notes");
    let b = PathBuf::from("NOTES");
    assert_eq!(
        validate(&BTreeSet::from([&a, &b])).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}
