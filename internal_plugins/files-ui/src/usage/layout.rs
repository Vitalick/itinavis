//! Supply filtered, stable snapshot indices to the optional treemap module.
use super::{Kind, SizeMap};
use itinavis_analysis::map;
pub(super) use map::{MAX_DEPTH, ROOT_ITEMS, Region, Target, Tile};

pub(super) fn key(target: Target) -> (&'static str, usize) {
    let name = match target {
        Target::Entry(_) => "size-tile",
        Target::Others(_) => "size-others",
        Target::Unknown(_) => "size-unknown",
    };
    (name, target.id())
}

impl map::Snapshot for SizeMap {
    fn node(&self, id: usize) -> map::Node {
        let Some(node) = self.report.nodes.get(id) else {
            return map::Node::default();
        };
        map::Node {
            bytes: node.bytes,
            unknown: self.unknown.get(&id).copied().unwrap_or_default(),
            folder: node.kind == Kind::Folder,
        }
    }

    fn child(&self, folder: usize, index: usize) -> Option<usize> {
        self.report.nodes.get(folder)?;
        self.children(folder).get(index).copied()
    }
}

impl SizeMap {
    pub(super) fn region(&self, folder: usize) -> Region {
        Region {
            folder,
            start: 0,
            bytes: self.report.nodes[folder].bytes,
        }
    }

    pub(super) fn viewport(&self) -> Region {
        self.zoom
            .last()
            .copied()
            .unwrap_or_else(|| self.region(self.root))
    }

    fn children(&self, folder: usize) -> &[usize] {
        if folder == self.root {
            &self.visible
        } else {
            self.filtered
                .get(&folder)
                .unwrap_or(&self.report.nodes[folder].children)
        }
    }

    pub(super) fn zoom_target(&self, target: Target) -> Option<Region> {
        let region = match target {
            Target::Entry(id) if self.report.nodes[id].kind == Kind::Folder => self.region(id),
            Target::Others(r) if r.start < self.children(r.folder).len() => r,
            _ => return None,
        };
        (region != self.viewport()).then_some(region)
    }

    pub(super) fn layout(&self, width: f32, height: f32) -> Vec<Tile> {
        map::layout(self, self.viewport(), width, height, self.depth)
    }
}
