use super::{DirectoryScan, HashMap, Location, Path, Report, io};
use std::collections::HashSet;

pub(crate) type DirectoryId = (u64, u64);

#[derive(Debug, Default)]
pub(crate) struct Directories {
    nodes: HashMap<usize, DirectoryId>,
    root: Option<DirectoryId>,
    seen: HashSet<DirectoryId>,
}

pub(crate) fn directory_id(path: &Path) -> io::Result<DirectoryId> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((meta.dev(), meta.ino()))
}

impl DirectoryScan for Directories {
    fn visit_summary(&mut self, _: &Location, folder: &Path) -> io::Result<bool> {
        directory_id(folder).map(|id| self.seen.insert(id))
    }

    fn visit_directory(
        &mut self,
        path: &Path,
        cached: &mut HashMap<&Path, &Report>,
    ) -> io::Result<Option<DirectoryId>> {
        let id = directory_id(path)?;
        if self.seen.contains(&id) {
            return Ok(None);
        }
        if let Some(branch) = cached.get(path) {
            // A cached total is indivisible. If only part overlaps, descend
            // normally so directories unique to this path are still counted.
            if branch.directories.root == Some(id)
                && self.seen.is_disjoint(&branch.directories.seen)
            {
                self.seen.extend(&branch.directories.seen);
                return Ok(Some(id));
            }
            cached.remove(path);
        }
        self.seen.insert(id);
        Ok(Some(id))
    }

    fn set_root(&mut self, physical: DirectoryId) {
        self.root = Some(physical);
    }

    fn record(&mut self, node: usize, physical: DirectoryId) {
        self.nodes.insert(node, physical);
    }

    fn attach(&mut self, branch: &Self, offset: usize) {
        self.nodes.extend(
            branch
                .nodes
                .iter()
                .map(|(id, physical)| (id + offset, *physical)),
        );
    }

    fn restore(&self, id: usize, next: &mut Self, new: usize) {
        if let Some(&physical) = self.nodes.get(&id) {
            next.nodes.insert(new, physical);
            next.seen.insert(physical);
            if new == 0 {
                next.root = Some(physical);
            }
        }
    }
}
