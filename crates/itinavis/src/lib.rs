//! Recursive workspace layout. Leaf IDs remain stable as neighboring panes change.
pub type PaneId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Axis {
    Columns,
    Rows,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Layout {
    Pane(PaneId),
    Split {
        axis: Axis,
        children: Box<[Layout; 2]>,
    },
}

impl Layout {
    /// Visit the pane groups in display order, independent of creation order.
    pub fn panes(&self) -> Vec<PaneId> {
        let mut panes = Vec::new();
        let mut pending = vec![self];
        while let Some(node) = pending.pop() {
            match node {
                Self::Pane(id) => panes.push(*id),
                Self::Split { children, .. } => pending.extend(children.iter().rev()),
            }
        }
        panes
    }

    fn swap(&mut self, a: PaneId, b: PaneId) {
        match self {
            Self::Pane(p) if *p == a => *p = b,
            Self::Pane(p) if *p == b => *p = a,
            Self::Pane(_) => {}
            Self::Split { children, .. } => {
                for child in children.iter_mut() {
                    child.swap(a, b);
                }
            }
        }
    }

    /// Drop on the center to swap groups or on an edge to split the target.
    pub fn dock(&mut self, source: PaneId, target: PaneId, edge: Option<(Axis, bool)>) -> bool {
        let ids = self.panes();
        if source == target || !ids.contains(&source) || !ids.contains(&target) {
            return false;
        }
        if let Some((axis, before)) = edge {
            self.close(source);
            self.split(target, source, axis);
            if before {
                self.swap(source, target);
            }
        } else {
            self.swap(source, target);
        }
        true
    }

    pub fn first(&self) -> PaneId {
        match self {
            Self::Pane(id) => *id,
            Self::Split { children, .. } => children[0].first(),
        }
    }

    /// Return a leaf in the nearest sibling subtree.
    pub fn neighbor(&self, id: PaneId) -> Option<PaneId> {
        self.neighbor_position(id).map(|(pane, _, _)| pane)
    }

    /// Nearest destination, divider axis, and whether it follows the source.
    pub fn neighbor_position(&self, id: PaneId) -> Option<(PaneId, Axis, bool)> {
        let Self::Split { children, axis } = self else {
            return None;
        };
        for (i, child) in children.iter().enumerate() {
            if matches!(child, Self::Pane(p) if *p == id) {
                return Some((children[1 - i].first(), *axis, i == 0));
            }
            if let Some(neighbor) = child.neighbor_position(id) {
                return Some(neighbor);
            }
        }
        None
    }

    pub fn split(&mut self, id: PaneId, new_id: PaneId, axis: Axis) -> bool {
        match self {
            Self::Pane(p) if *p == id => {
                *self = Self::Split {
                    axis,
                    children: Box::new([Self::Pane(id), Self::Pane(new_id)]),
                };
                true
            }
            Self::Pane(_) => false,
            Self::Split { children, .. } => children.iter_mut().any(|c| c.split(id, new_id, axis)),
        }
    }

    /// Collapse the parent of a removed leaf. Keep the last pane open.
    pub fn close(&mut self, id: PaneId) -> bool {
        let Self::Split { children, .. } = self else {
            return false;
        };
        for i in 0..2 {
            if matches!(children[i], Self::Pane(p) if p == id) {
                *self = std::mem::replace(&mut children[1 - i], Self::Pane(id));
                return true;
            }
        }
        children.iter_mut().any(|c| c.close(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_key_names_follow_the_platform_without_changing_english_verbs() {
        let enter = shortcut("Enter");
        for language in ["en", "ru"] {
            for key in [
                "command.ssh_draft",
                "command.dispatch.direct_hint",
                "command.dispatch.send_draft",
                "search.results.hint",
                "server.connection.double_click_hint",
                "terminal.end.reconnect",
                "transfer.copy.choose_keys",
            ] {
                let text = label_in(key, language);
                assert!(text.contains(&enter), "{key} in {language}: {text}");
            }
        }
        assert!(label_in("ssh.profile.invalid_name", "en").starts_with("Enter "));
    }

    #[test]
    fn moving_panes_keeps_existing_subtrees_and_display_order() {
        let mut tree = Layout::Pane(3);
        tree.split(3, 5, Axis::Rows);
        tree.split(5, 1, Axis::Columns);
        assert!(tree.dock(3, 1, None));
        assert_eq!(tree.panes(), [1, 5, 3]);
        assert!(tree.dock(3, 1, Some((Axis::Rows, true))));
        assert_eq!(tree.panes(), [3, 1, 5]);
        assert_eq!(tree.neighbor(1), Some(3));
        assert!(!tree.dock(3, 3, None));
        assert!(!tree.dock(5, 99, Some((Axis::Rows, false))));
        assert_eq!(tree.panes(), [3, 1, 5]);
    }
    #[test]
    fn nested_splits_choose_the_closest_peer_and_collapse_locally() {
        let mut layout = Layout::Pane(0);
        assert!(!layout.close(0));
        assert!(layout.split(0, 1, Axis::Columns));
        assert!(layout.split(1, 2, Axis::Rows));
        assert!(layout.split(1, 3, Axis::Columns));
        assert_eq!(layout.neighbor(3), Some(1));
        assert!(layout.close(1));
        assert_eq!(layout.neighbor(3), Some(2));
        assert_eq!(layout.neighbor(0), Some(3));
    }
}

rust_i18n::i18n!("locales", fallback = "en");

mod shortcuts;
pub mod sizes;
pub use shortcuts::{mac_binding, shortcut};

pub fn label(key: &str) -> String {
    label_in(key, &rust_i18n::locale())
}

/// Resolve a notice using its owning window's language.
pub fn label_in(key: &str, language: &str) -> String {
    let mut text = rust_i18n::t!(key, locale = language).into_owned();
    // In English, “Enter” can also be a verb. Translate only explicit key names.
    if text.contains("{enter_key}") {
        text = text.replace("{enter_key}", &shortcut("Enter"));
    }
    if cfg!(target_os = "macos") && text.contains('+') {
        // Inline prose only. Structured keycaps use shortcut() for chords
        // whose macOS binding differs from the original key.
        text.replace("Ctrl+Shift+", "⇧⌘")
            .replace("Ctrl+", "⌘")
            .replace("Alt+", "⌥")
            .replace("Shift+", "⇧")
    } else {
        text
    }
}
