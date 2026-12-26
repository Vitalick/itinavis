use super::{DirectoryScan, HashMap, Location, Metadata, Path, Report, io};

#[derive(Debug, Default)]
pub(crate) struct Directories {}
#[derive(Clone, Copy)]
pub(crate) struct DirectoryId;

impl DirectoryScan for Directories {
    fn visit_summary(&mut self, root: &Location, folder: &Path) -> io::Result<bool> {
        crate::listings::check_folder(root.source.as_ref(), folder).map(|()| true)
    }

    fn skip_entry(meta: &Metadata) -> bool {
        use std::os::windows::fs::MetadataExt;
        // Skip every reparse point, including junctions.
        meta.file_attributes() & 0x400 != 0
    }

    fn visit_directory(
        &mut self,
        _: &Path,
        _: &mut HashMap<&Path, &Report>,
    ) -> io::Result<Option<DirectoryId>> {
        // Listings already exclude reparse points, so paths are counted independently.
        Ok(Some(DirectoryId))
    }
}
