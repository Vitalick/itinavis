use super::*;
use std::path::{Component, Prefix};

pub(super) struct Native;
impl ProfilePaths for Native {
    fn bookmark_key(path: &str) -> String {
        path.replace('/', "\\").to_lowercase()
    }

    fn restorable(path: &Path) -> bool {
        // Only restore drive paths, excluding network shares and devices.
        matches!(path.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }

    fn valid_program(path: &str) -> bool {
        !path.contains(['"', '|', '?', '*', '<', '>'])
    }
}
