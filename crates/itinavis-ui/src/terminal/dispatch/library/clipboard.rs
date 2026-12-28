//! An internal clipboard preserves command properties without exposing
//! command bodies or replacing the text consumed by a send-string action.
use super::*;
use catalog::{Change, caption, contains, parent};

pub(super) struct Clipboard {
    sources: Vec<String>,
    snapshot: Entries,
    pub(super) cut: bool,
}

impl Clipboard {
    fn paste(&self, saved: &Entries, folder: &str) -> Result<Change, &'static str> {
        if self.cut && &self.snapshot != saved {
            return Err("snippet.error");
        }
        let mut next = Change {
            entries: saved.clone(),
            ..Default::default()
        };
        let mut used = saved.ordered().into_iter().collect::<BTreeSet<_>>();
        let source_order = self.snapshot.ordered();
        for source in &self.sources {
            if contains(source, folder) {
                return Err("snippet.invalid_path");
            }
            let mut dest = format!("{}{}", folder, &source[parent(source).len()..]);
            if self.cut {
                if source == &dest {
                    continue;
                }
                if source.ends_with('/') {
                    // Folders are selected individually. Checkmarked rows are commands.
                    return next.entries.rename(source, &dest);
                }
                if !used.insert(dest.clone()) {
                    return Err("snippet.exists");
                }
                let command = next.entries.remove(source).ok_or("snippet.error")?;
                next.entries.insert(dest.clone(), command);
                if !parent(source).is_empty() {
                    next.entries.tree.folders.insert(parent(source).to_owned());
                }
                next.renamed.insert(source.clone(), dest.clone());
            } else {
                let mut n = 2;
                while used.contains(&dest) {
                    dest = format!(
                        "{}{} ({n}){}",
                        folder,
                        caption(source),
                        if source.ends_with('/') { "/" } else { "" }
                    );
                    n += 1;
                }
                used.insert(dest.clone());
                for path in source_order.iter().filter(|name| contains(source, name)) {
                    let new = format!("{}{}", dest, &path[source.len()..]);
                    if let Some(command) = self.snapshot.get(path) {
                        next.entries.insert(new.clone(), command.clone());
                    } else {
                        next.entries.tree.folders.insert(new.clone());
                    }
                    if next.entries.tree.order == sidebar_tree::TreeOrder::Manual {
                        next.entries.tree.manual.push(new);
                    }
                }
            }
            next.selected = dest;
        }
        for item in &mut next.entries.tree.manual {
            if let Some(new) = next.renamed.get(item) {
                item.clone_from(new);
            }
        }
        Ok(next)
    }
}

impl Library {
    pub(super) fn copy_rows(&mut self, key: &CommandKey, cut: bool, cx: &mut Context<Self>) {
        if key.imported || self.busy {
            return;
        }
        let use_marks =
            self.marked.contains(&key.name) || (key.name.is_empty() && !self.marked.is_empty());
        let sources = if use_marks {
            self.marked.iter().cloned().collect()
        } else if key.name.is_empty() {
            return;
        } else {
            vec![key.name.clone()]
        };
        self.clipboard = Some(Clipboard {
            sources,
            snapshot: self.saved.clone(),
            cut,
        });
        if use_marks {
            // Return to normal navigation so clicking a folder selects the paste target.
            self.clear_marks();
            self.show_checks = false;
        }
        self.status = Some(if cut {
            "snippet.cut_ready"
        } else {
            "snippet.copied"
        });
        cx.notify();
    }

    pub(super) fn paste_rows(&mut self, folder: &str, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(clip) = self.clipboard.as_ref() else {
            return;
        };
        match clip.paste(&self.saved, folder) {
            Ok(change) if change.entries != self.saved => self.commit_tree(change, win, cx),
            Ok(_) => {
                if clip.cut {
                    self.clipboard = None;
                }
                self.status = None;
                cx.notify();
            }
            Err(error) => {
                self.status = Some(error);
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Clipboard, Command, Entries};

    #[test]
    fn paste_preserves_nested_properties_and_never_overwrites_or_cuts_stale_rows() {
        let mut entries =
            Entries::from([("A/Test".into(), Command::new("{{value}}".into(), "Path"))]);
        entries.tree.folders.insert("A/Empty/".into());
        let mut clip = Clipboard {
            sources: vec!["A/".into()],
            snapshot: entries.clone(),
            cut: false,
        };
        let copied = clip.paste(&entries, "").unwrap().entries;
        assert_eq!(copied["A (2)/Test"].prompt(), Some("Path"));
        assert!(copied.folders().contains("A (2)/Empty/"));
        clip.cut = true;
        assert!(clip.paste(&entries, "A/Empty/").is_err());
        assert!(clip.paste(&copied, "Else/").is_err());
        let moved = clip.paste(&entries, "Else/").unwrap();
        assert_eq!(moved.renamed["A/Test"], "Else/A/Test");
        assert!(!moved.entries.contains_key("A/Test"));
        assert_eq!(moved.entries["Else/A/Test"], entries["A/Test"]);
    }
}
