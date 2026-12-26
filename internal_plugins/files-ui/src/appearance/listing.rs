use std::path::Path;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix::Native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Native;

trait Listing {
    const HAS_ATTRIBUTES: bool;
    fn matches_folder_icon(rule: &str, path: &Path) -> bool;
}

pub(super) const SEPARATE_DOT_FILTER: bool = Native::HAS_ATTRIBUTES;

pub(crate) fn has_attributes(remote: bool) -> bool {
    !remote && Native::HAS_ATTRIBUTES
}

pub(crate) fn matches_folder_icon(rule: &str, path: &Path) -> bool {
    Path::new(rule) == path || Native::matches_folder_icon(rule, path)
}

#[test]
fn remote_listings_use_permissions_and_folder_rules_match_the_same_path() {
    assert!(!has_attributes(true));
    assert!(matches_folder_icon("folder", Path::new("folder")));
    assert!(!matches_folder_icon("folder", Path::new("other")));
}
