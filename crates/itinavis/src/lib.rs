//! Recursive workspace layout. Leaf IDs remain stable as neighboring panes change.
pub type PaneId = usize;

#[derive(Clone, Copy)]
pub enum Axis {
    Columns,
    Rows,
}

#[derive(Clone)]
pub enum Layout {
    Pane(PaneId),
    Split {
        axis: Axis,
        children: Box<[Layout; 2]>,
    },
}

impl Layout {
    pub fn first(&self) -> PaneId {
        match self {
            Self::Pane(id) => *id,
            Self::Split { children, .. } => children[0].first(),
        }
    }

    /// Return a leaf in the nearest sibling subtree.
    pub fn neighbor(&self, id: PaneId) -> Option<PaneId> {
        let Self::Split { children, .. } = self else {
            return None;
        };
        for (i, child) in children.iter().enumerate() {
            if matches!(child, Self::Pane(p) if *p == id) {
                return Some(children[1 - i].first());
            }
            if let Some(neighbor) = child.neighbor(id) {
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
    fn both_locales_cover_the_same_actions() {
        let keys = |text: &'static str| {
            text.lines()
                .filter_map(|line| line.split_once(':').map(|(key, _)| key))
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(
            keys(include_str!("../locales/en.yml")),
            keys(include_str!("../locales/ru.yml"))
        );
        assert_eq!(rust_i18n::t!("copy", locale = "ru"), "Копировать");
        assert_eq!(rust_i18n::t!("operations", locale = "en"), "Transfers");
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

pub fn label(key: &str) -> String {
    rust_i18n::t!(key).into_owned()
}
