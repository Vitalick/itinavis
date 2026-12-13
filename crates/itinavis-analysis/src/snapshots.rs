//! Recent scans for one pane. A subtree view shares the original node array.
use super::{Analyzer, Entry, Kind, Location, Report, Scan, command::SizeCommand, walk};
use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::Arc,
};

/// Keep the latest scan even for a very large tree, limiting additional retained trees.
#[derive(Clone, Default)]
pub struct Snapshots {
    trees: VecDeque<(Location, Arc<Report>)>,
    summary_only: bool,
}

impl Snapshots {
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

    /// Remember a completed scan only after its owner accepts the result.
    pub fn insert(&mut self, location: Location, report: Arc<Report>) {
        if report.nodes.is_empty() {
            self.summary_only = true;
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
        let before = self.trees.len();
        self.trees.retain(|(base, _)| {
            !Arc::ptr_eq(&base.source, &change.source)
                || !(base.path.starts_with(&change.path) || change.path.starts_with(&base.path))
        });
        before != self.trees.len()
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
        for (base, report) in &self.trees {
            if Arc::ptr_eq(&base.source, &location.source)
                && base.path.parent() == Some(&location.path)
                && let Some(entry) = entries
                    .iter_mut()
                    .find(|e| e.kind == Kind::Folder && e.path == base.path)
            {
                entry.size = Some(report.progress.bytes);
            }
        }
    }

    /// Scan a missing root on a worker. For a partially covered tree the built-in
    /// walker can skip cached branches, which a full external scan cannot do.
    /// Only a legacy local scanner may return just a total for a measurement.
    pub fn scan(&self, location: &Location, scan: &Scan, require_tree: bool) -> io::Result<Report> {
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
        {
            if !self.summary_only
                && let Some(report) = program.export(location, scan)?
            {
                if !require_tree || !report.nodes.is_empty() {
                    return Ok(report);
                }
            } else if !require_tree {
                return program.analyze(location, scan);
            }
        }
        walk(location, scan, true, &cached)
    }
}

impl Report {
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
