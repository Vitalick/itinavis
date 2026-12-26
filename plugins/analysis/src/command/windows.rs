use super::{Entry, ExportAttributes, Kind, Path, PathBuf};
use itinavis_files::{FileSource, LocalFiles};

#[derive(Default)]
pub(super) struct Attributes(Option<std::collections::HashMap<PathBuf, (bool, bool)>>);

impl ExportAttributes for Attributes {
    fn entry(&mut self, parent: &Path, path: PathBuf, kind: Kind, bytes: u64) -> Entry {
        // Windows provides both visibility bits in a directory listing. Avoid
        // opening a separate metadata handle for every row in the export.
        let attributes = self.0.get_or_insert_with(|| {
            if !matches!(LocalFiles.is_link(parent), Ok(false)) {
                return Default::default();
            }
            LocalFiles
                .list_tree(parent)
                .unwrap_or_default()
                .into_iter()
                .map(|entry| (entry.path, (entry.hidden, entry.system)))
                .collect()
        });
        let (hidden, system) = attributes.remove(&path).unwrap_or_default();
        Entry {
            path,
            kind,
            size: Some(bytes),
            metadata: Default::default(),
            hidden,
            system,
        }
    }
}
