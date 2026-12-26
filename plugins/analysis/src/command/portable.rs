use super::{Entry, ExportAttributes, Kind, Path, PathBuf};

#[derive(Default)]
pub(super) struct Attributes;

impl ExportAttributes for Attributes {
    fn entry(&mut self, _: &Path, path: PathBuf, kind: Kind, bytes: u64) -> Entry {
        Entry::from_scan(path, kind, bytes)
    }
}
