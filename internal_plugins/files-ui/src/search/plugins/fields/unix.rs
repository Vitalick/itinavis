use super::{NativeProperties, SearchProperties, paired_file};
use std::path::Path;

impl SearchProperties for NativeProperties {
    const NAMES: &'static [(&'static str, &'static str)] = &[];

    fn value(_path: &Path, _key: &str) -> Option<String> {
        None
    }

    fn paired(_path: &Path, other: &Path) -> Option<bool> {
        paired_file(other, |_| true)
    }
}
