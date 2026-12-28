//! A folder key always ends in '/'. This keeps names shared by a command
//! and an implicit folder distinct, including in manual ordering and moves.
use super::{Entries, store};
use crate::sidebar_tree::{DropPosition, TreeOrder};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn parent(path: &str) -> &str {
    path.trim_end_matches('/')
        .rfind('/')
        .map_or("", |i| &path[..=i])
}

pub(super) fn caption(path: &str) -> &str {
    path[parent(path).len()..].trim_end_matches('/')
}

pub(super) fn contains(source: &str, path: &str) -> bool {
    source == path || (source.ends_with('/') && path.starts_with(source))
}

#[derive(Clone, Default)]
pub(super) struct Change {
    pub(super) entries: Entries,
    pub(super) renamed: BTreeMap<String, String>,
    pub(super) selected: String,
}

impl Entries {
    pub(super) fn folders(&self) -> BTreeSet<String> {
        let mut folders = BTreeSet::new();
        for path in self.keys().chain(self.tree.folders.iter()) {
            for (end, _) in path.match_indices('/') {
                folders.insert(path[..=end].to_owned());
            }
        }
        folders
    }

    pub(super) fn ordered(&self) -> Vec<String> {
        let mut children = BTreeMap::<String, Vec<String>>::new();
        for item in self.keys().cloned().chain(self.folders()) {
            children
                .entry(parent(&item).to_owned())
                .or_default()
                .push(item);
        }
        let order = self.tree.order;
        let ranks = self
            .tree
            .manual
            .iter()
            .enumerate()
            .map(|(i, key)| (key, i))
            .collect::<BTreeMap<_, _>>();
        // Keep commands before folders in automatic modes, so a large expanded
        // folder never hides the root commands below the first viewport.
        let mut rows = Vec::new();
        let mut stack = vec![String::new()];
        while let Some(node) = stack.pop() {
            if let Some(mut items) = children.remove(&node) {
                if order == TreeOrder::Manual {
                    items.sort_by_cached_key(|name| ranks.get(name).copied().unwrap_or(usize::MAX));
                } else {
                    items.sort_by(|a, b| {
                        a.ends_with('/')
                            .cmp(&b.ends_with('/'))
                            .then_with(|| order.compare(caption(a), caption(b)))
                    });
                }
                stack.extend(items.into_iter().rev());
            }
            if !node.is_empty() {
                rows.push(node);
            }
        }
        rows
    }

    pub(super) fn set_order(&mut self, order: TreeOrder) {
        if order == TreeOrder::Manual {
            self.tree.manual = self.ordered();
        } else {
            self.tree.manual.clear();
        }
        self.tree.order = order;
    }

    pub(super) fn delete_path(&mut self, source: &str) {
        self.retain(|name, _| !contains(source, name));
        self.tree.folders.retain(|name| !contains(source, name));
        self.tree.manual.retain(|name| !contains(source, name));
    }

    pub(super) fn rename(&self, source: &str, dest: &str) -> Result<Change, &'static str> {
        if source.ends_with('/') != dest.ends_with('/')
            || contains(source, dest)
            || !store::valid(dest.strip_suffix('/').unwrap_or(dest), "x")
        {
            return Err("snippet.invalid_path");
        }
        let nodes = self.ordered();
        if nodes.iter().any(|name| name == dest) {
            return Err("snippet.exists");
        }
        let mut next = self.clone();
        let mut renamed = BTreeMap::new();
        for name in nodes.into_iter().filter(|n| contains(source, n)) {
            let new = format!("{}{}", dest, &name[source.len()..]);
            if let Some(command) = next.remove(&name) {
                next.insert(new.clone(), command);
            } else if next.tree.folders.remove(&name) || name == source {
                next.tree.folders.insert(new.clone());
            }
            renamed.insert(name, new);
        }
        if renamed.is_empty() || !next.valid() {
            return Err("snippet.invalid_path");
        }
        if parent(source) != parent(dest) && !parent(source).is_empty() {
            next.tree.folders.insert(parent(source).to_owned());
        }
        for item in &mut next.tree.manual {
            if let Some(new) = renamed.get(item) {
                item.clone_from(new);
            }
        }
        Ok(Change {
            entries: next,
            selected: dest.to_owned(),
            renamed,
        })
    }

    pub(super) fn move_to(
        &self,
        source: &str,
        target: &str,
        position: DropPosition,
    ) -> Result<Change, &'static str> {
        let dest = destination(source, target, position).ok_or("snippet.invalid_path")?;
        let mut next = self.clone();
        next.set_order(TreeOrder::Manual);
        let order = &mut next.tree.manual;
        let index = order
            .iter()
            .position(|name| name == source)
            .ok_or("snippet.invalid_path")?;
        let item = order.remove(index);
        let index = order
            .iter()
            .position(|name| name == target)
            .ok_or("snippet.invalid_path")?;
        order.insert(
            match position {
                DropPosition::Before => index,
                DropPosition::After => index + 1,
                DropPosition::Inside => order.len(),
            },
            item,
        );
        if dest == source {
            Ok(Change {
                entries: next,
                selected: dest,
                ..Default::default()
            })
        } else {
            next.rename(source, &dest)
        }
    }
}

pub(super) fn destination(source: &str, target: &str, pos: DropPosition) -> Option<String> {
    if contains(source, target) || (pos == DropPosition::Inside && !target.ends_with('/')) {
        return None;
    }
    let folder = if pos == DropPosition::Inside {
        target
    } else {
        parent(target)
    };
    Some(format!("{}{}", folder, &source[parent(source).len()..]))
}

#[cfg(test)]
mod tests {
    use super::super::Command;
    use super::*;

    #[test]
    fn folders_and_manual_order_round_trip_with_same_named_commands() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("commands.json");
        let before = Entries::from([
            ("Host".into(), Command::Plain("a".into())),
            ("Host/B".into(), Command::Plain("b".into())),
            ("Host/Nested/A".into(), Command::Plain("c".into())),
            ("Node 2".into(), Command::Plain("d".into())),
            ("Node 10".into(), Command::Plain("e".into())),
        ]);
        let mut next = before.clone();
        next.tree.folders.insert("Empty/".into());
        next.set_order(TreeOrder::Logical);
        assert_eq!(&next.ordered()[..3], ["Host", "Node 2", "Node 10"]);
        assert!(
            next.move_to("Host/", "Host/Nested/", DropPosition::Inside)
                .is_err()
        );
        assert!(
            next.move_to("Host/", "Host/Nested/A", DropPosition::After)
                .is_err()
        );
        assert!(next.rename("Host/", "Empty/").is_err());
        let next = next
            .move_to("Host/", "Empty/", DropPosition::Inside)
            .unwrap();
        assert_eq!(next.renamed["Host/B"], "Empty/Host/B");
        assert!(next.entries.contains_key("Host"));
        let next = next
            .entries
            .move_to("Empty/", "Host", DropPosition::Before)
            .unwrap();
        assert_eq!(
            &next.entries.ordered()[..5],
            [
                "Empty/",
                "Empty/Host/",
                "Empty/Host/B",
                "Empty/Host/Nested/",
                "Empty/Host/Nested/A"
            ]
        );
        store::update(&path, &Entries::default(), &next.entries).unwrap();
        let mut saved = store::load(&path).unwrap();
        assert_eq!(saved, next.entries);
        saved.set_order(TreeOrder::Alphabetic);
        assert_eq!(&saved.ordered()[..3], ["Host", "Node 10", "Node 2"]);
        saved.delete_path("Empty/Host/");
        assert!(saved.folders().contains("Empty/"));
        assert_eq!(saved.len(), 3);
    }
}
