//! Recent scans for one pane. A subtree view shares the original node array.
use super::{
    Analyzer, Entry, FolderSize, Kind, Location, Report, Scan, command::SizeCommand, walk,
};
use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::Arc,
};

/// Keep the latest scan even for a very large tree, limiting additional retained trees.
#[derive(Clone, Default)]
pub struct Snapshots {
    trees: VecDeque<(Location, Arc<Report>)>,
    totals: VecDeque<(Location, Arc<Report>)>,
}

impl Snapshots {
    /// Workers can reuse branches, but never need copies of individual totals.
    pub fn trees_only(&self) -> Self {
        Self {
            trees: self.trees.clone(),
            totals: VecDeque::new(),
        }
    }

    /// Locate a directory by source identity and path, without touching the source.
    pub fn get(&self, location: &Location) -> Option<(Arc<Report>, usize)> {
        self.trees.iter().find_map(|(base, report)| {
            if !Arc::ptr_eq(&base.source, &location.source) {
                return None;
            }
            let mut id = 0;
            for name in location.path.strip_prefix(&base.path).ok()? {
                id = *report.nodes[id].children.iter().find(|&&child| {
                    let node = &report.nodes[child];
                    node.kind == Kind::Folder && node.name == name
                })?;
            }
            Some((report.clone(), id))
        })
    }

    /// A fast measurement applies to one exact folder. It cannot answer
    /// queries about descendants and must never be treated as a map.
    pub fn total(&self, location: &Location) -> Option<Arc<Report>> {
        self.totals
            .iter()
            .find(|(base, _)| {
                Arc::ptr_eq(&base.source, &location.source) && base.path == location.path
            })
            .map(|(_, report)| report.clone())
    }

    /// Remember a completed scan only after its owner accepts the result.
    pub fn insert(&mut self, location: Location, report: Arc<Report>) {
        if report.nodes.is_empty() {
            if self.get(&location).is_none() {
                self.totals.retain(|(base, _)| {
                    !Arc::ptr_eq(&base.source, &location.source) || base.path != location.path
                });
                self.totals.push_front((location, report));
                self.totals.truncate(512);
            }
            return;
        }
        self.invalidate(&location);
        self.trees.push_front((location, report));
        let mut nodes = self.trees.iter().map(|(_, r)| r.nodes.len()).sum::<usize>();
        while self.trees.len() > 1 && (self.trees.len() > 16 || nodes > 500_000) {
            if let Some((_, oldest)) = self.trees.pop_back() {
                nodes -= oldest.nodes.len();
            }
        }
    }

    /// Drop affected roots and their descendants, retaining independent sources.
    pub fn invalidate(&mut self, change: &Location) -> bool {
        let before = self.trees.len() + self.totals.len();
        let keep = |(base, _): &(Location, Arc<Report>)| {
            !Arc::ptr_eq(&base.source, &change.source)
                || !(base.path.starts_with(&change.path) || change.path.starts_with(&base.path))
        };
        self.trees.retain(keep);
        self.totals.retain(keep);
        before != self.trees.len() + self.totals.len()
    }

    /// Compare a fresh, unfiltered listing with its cached directory before restoring sizes.
    pub fn restore(&mut self, location: &Location, entries: &mut [Entry]) {
        if let Some((report, root)) = self.get(location) {
            let mut children: HashMap<_, _> = report.nodes[root]
                .children
                .iter()
                .map(|&id| &report.nodes[id])
                .map(|node| (node.name.as_os_str(), node))
                .collect();
            let count = children.len() + report.omitted.get(&root).copied().unwrap_or_default();
            let changed = (report.nodes[root].complete && entries.len() != count)
                || entries.iter_mut().any(|entry| {
                    let name = entry.path.file_name().unwrap_or_default();
                    let Some(node) = children.remove(name) else {
                        // A scan deliberately omits links and may lack unreadable children.
                        return false;
                    };
                    if entry.kind == Kind::Folder {
                        entry.size = Some(node.bytes);
                    }
                    entry.kind != node.kind
                        || entry.size != Some(node.bytes)
                        || entry.hidden != node.hidden
                        || entry.system != node.system
                });
            if changed || !children.is_empty() {
                self.invalidate(location);
                for entry in entries.iter_mut().filter(|e| e.kind == Kind::Folder) {
                    entry.size = None;
                }
            }
        } else {
            self.fill_sizes(location, entries);
        }
    }

    /// Restore individually measured sizes to a subset of the listing.
    pub fn fill_sizes(&self, location: &Location, entries: &mut [Entry]) {
        let sizes: HashMap<_, _> = self
            .totals
            .iter()
            .chain(&self.trees)
            .filter(|(base, _)| {
                Arc::ptr_eq(&base.source, &location.source)
                    && base.path.parent() == Some(&location.path)
            })
            .map(|(base, report)| (base.path.as_path(), report.progress.bytes))
            .collect();
        if sizes.is_empty() {
            return;
        }
        for entry in entries.iter_mut().filter(|e| e.kind == Kind::Folder) {
            if let Some(&size) = sizes.get(entry.path.as_path()) {
                entry.size = Some(size);
            }
        }
    }

    /// Scan a missing root on a worker. For a partially covered tree the built-in
    /// walker can skip cached branches, which a full external scan cannot do.
    /// Summary requests never build, import or merge a tree.
    pub fn scan(&self, location: &Location, scan: &Scan, require_tree: bool) -> io::Result<Report> {
        if !require_tree {
            return FolderSize.analyze(location, scan);
        }
        let cached = self
            .trees
            .iter()
            .filter(|(base, _)| {
                Arc::ptr_eq(&base.source, &location.source)
                    && base.path != location.path
                    && base.path.starts_with(&location.path)
            })
            .map(|(base, report)| (base.path.as_path(), report.as_ref()))
            .collect::<HashMap<_, _>>();
        if cached.is_empty()
            && !location.source.is_remote()
            && let Some(program) = SizeCommand::configured()
            && let Some(report) = program.export(location, scan)?
            && !report.nodes.is_empty()
        {
            return Ok(report);
        }
        walk::<true>(location, scan, cached)
    }
}

impl Report {
    #[cfg(unix)]
    pub(super) fn visit_directory(
        &mut self,
        path: &std::path::Path,
        cached: &mut HashMap<&std::path::Path, &Report>,
    ) -> io::Result<Option<(u64, u64)>> {
        let id = super::directory_id(path)?;
        if self.directories.contains(&id) {
            return Ok(None);
        }
        if let Some(branch) = cached.get(path) {
            // A cached total is indivisible. If only part overlaps, descend
            // normally so directories unique to this path are still counted.
            if branch.directory_root == Some(id)
                && self.directories.is_disjoint(&branch.directories)
            {
                self.directories.extend(&branch.directories);
                return Ok(Some(id));
            }
            cached.remove(path);
        }
        self.directories.insert(id);
        Ok(Some(id))
    }

    // Rebase the indices once when a larger scan absorbs a previously measured directory.
    pub(super) fn attach(
        &mut self,
        parent: usize,
        directory: &Entry,
        branch: &Self,
        scan: &Scan,
    ) -> io::Result<()> {
        let offset = self.nodes.len();
        self.nodes.reserve(branch.nodes.len());
        self.nodes[parent].children.push(offset);
        for node in &branch.nodes {
            scan.check()?;
            let mut node = node.clone();
            node.parent = Some(node.parent.map_or(parent, |id| id + offset));
            for child in &mut node.children {
                *child += offset;
            }
            self.nodes.push(node);
        }
        self.nodes[offset].hidden = directory.hidden;
        self.nodes[offset].system = directory.system;
        self.nodes[offset].modified = directory.metadata.modified;
        self.skipped.extend(
            branch
                .skipped
                .iter()
                .map(|(id, count)| (id + offset, *count)),
        );
        #[cfg(unix)]
        self.directory_ids.extend(
            branch
                .directory_ids
                .iter()
                .map(|(id, physical)| (id + offset, *physical)),
        );
        self.omitted.extend(
            branch
                .omitted
                .iter()
                .map(|(id, count)| (id + offset, *count)),
        );
        for issue in &branch.issues {
            self.record_issue(
                issue.path.clone(),
                io::Error::new(issue.error.kind(), issue.error.to_string()),
            );
        }
        let p = &mut self.progress;
        p.bytes = p
            .bytes
            .checked_add(branch.progress.bytes)
            .ok_or(io::ErrorKind::InvalidData)?;
        p.files = p
            .files
            .checked_add(branch.progress.files)
            .ok_or(io::ErrorKind::InvalidData)?;
        p.folders = p
            .folders
            .checked_add(branch.progress.folders)
            .ok_or(io::ErrorKind::InvalidData)?;
        p.skipped = p
            .skipped
            .checked_add(branch.progress.skipped)
            .ok_or(io::ErrorKind::InvalidData)?;
        scan.publish(*p);
        Ok(())
    }
}
