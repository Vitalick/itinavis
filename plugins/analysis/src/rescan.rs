//! Rebuild the index in memory. Only the outermost selected folders perform I/O.
use super::*;
use std::collections::HashSet;

impl Report {
    /// Return a fresh snapshot rooted at `location`, which may itself be a
    /// subtree of this report. Failure or cancellation leaves the old tree intact.
    pub fn rescan_folders(
        &self,
        location: &Location,
        root: usize,
        selected: &HashSet<usize>,
        scan: &Scan,
    ) -> io::Result<Self> {
        let valid = |&id: &usize| self.nodes.get(id).is_some_and(|n| n.kind == Kind::Folder);
        if !valid(&root)
            || selected.is_empty()
            || selected.contains(&root)
            || !selected.iter().all(valid)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut next = Self::default();
        let mut stack = vec![(root, None)];
        let mut branches = Vec::new();
        let mut remainders = HashMap::new();
        while let Some((id, parent)) = stack.pop() {
            scan.check()?;
            let old = &self.nodes[id];
            if selected.contains(&id) {
                branches.push((id, parent, location.path.join(self.path_below(root, id))));
                continue;
            }
            let new = next.nodes.len();
            let mut node = old.clone();
            node.parent = parent;
            node.children.clear();
            if let Some(parent) = parent {
                next.nodes[parent].children.push(new);
            }
            if node.kind == Kind::Folder {
                next.progress.folders += 1;
                if let Some(&omitted) = self.omitted.get(&id) {
                    next.omitted.insert(new, omitted);
                }
                if let Some(&skipped) = self.skipped.get(&id) {
                    next.skipped.insert(new, skipped);
                    next.progress.skipped += skipped;
                }
                #[cfg(unix)]
                if let Some(&physical) = self.directory_ids.get(&id) {
                    next.directory_ids.insert(new, physical);
                    next.directories.insert(physical);
                    if new == 0 {
                        next.directory_root = Some(physical);
                    }
                }
                // Imported trees can contain a size without itemized files.
                if !old.complete {
                    let known: u64 = old.children.iter().map(|&i| self.nodes[i].bytes).sum();
                    if old.bytes > known {
                        remainders.insert(new, old.bytes - known);
                    }
                }
                node.complete = !next.skipped.contains_key(&new);
                node.bytes = 0;
                stack.extend(old.children.iter().map(|&child| (child, Some(new))));
            } else {
                next.count_file(node.bytes, scan)?;
            }
            next.nodes.push(node);
        }
        if branches.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        for issue in &self.issues {
            if issue.path.starts_with(&location.path)
                && !branches
                    .iter()
                    .any(|(_, _, path)| issue.path.starts_with(path))
            {
                next.record_issue(
                    issue.path.clone(),
                    io::Error::new(issue.error.kind(), issue.error.to_string()),
                );
            }
        }
        for (id, parent, path) in branches {
            scan.check()?;
            let old = &self.nodes[id];
            let branch = location.at(path.clone());
            let mut entry = Entry::posix(path, Kind::Folder, None);
            entry.hidden = old.hidden;
            entry.system = old.system;
            entry.metadata.modified = old.modified;
            walk_into::<true>(&branch, scan, HashMap::new(), &mut next, entry, parent)?;
        }
        next.fold_tree(scan, false, &remainders)?;
        next.progress.bytes = next.nodes[0].bytes;
        scan.publish(next.progress);
        Ok(next)
    }
}
