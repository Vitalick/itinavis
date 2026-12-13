//! Lay out only the visible part of a scan. Coordinates are in rems.
use super::{Kind, SizeMap};

pub(super) const ROOT_ITEMS: usize = 24;
const MAX_TILES: usize = 256;
pub(super) const MAX_DEPTH: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Region {
    pub folder: usize,
    pub start: usize,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Entry(usize),
    Others(Region),
    Unknown(usize),
}

impl Target {
    pub fn id(self) -> usize {
        match self {
            Self::Entry(id) | Self::Unknown(id) => id,
            Self::Others(region) => region.folder,
        }
    }

    pub fn key(self) -> (&'static str, usize) {
        let name = match self {
            Self::Entry(_) => "size-tile",
            Self::Others(_) => "size-others",
            Self::Unknown(_) => "size-unknown",
        };
        (name, self.id())
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub(super) struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn inset(self) -> Option<Self> {
        // Leave the folder's label and a frame outside its children's hitboxes.
        let area = Self {
            x: self.x + 0.1875,
            y: self.y + 1.375,
            width: self.width - 0.375,
            height: self.height - 1.5625,
        };
        (area.width >= 2. && area.height >= 1.).then_some(area)
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Tile {
    pub target: Target,
    pub bytes: u64,
    pub rect: Rect,
    pub expanded: bool,
}

impl Tile {
    fn new(target: Target, bytes: u64) -> Self {
        Self {
            target,
            bytes,
            rect: Rect::default(),
            expanded: false,
        }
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
        let mut tiles = Vec::new();
        if width > 0. && height > 0. {
            self.fill(
                self.viewport(),
                Rect {
                    width,
                    height,
                    ..Rect::default()
                },
                self.depth,
                &mut tiles,
            );
        }
        tiles
    }

    fn fill(&self, region: Region, area: Rect, depth: u8, tiles: &mut Vec<Tile>) {
        let start = tiles.len();
        let Region {
            folder,
            start: offset,
            bytes,
        } = region;
        // Reserve room for the grouped tail and unaccounted bytes separately.
        let limit = (MAX_TILES - start).saturating_sub(2);
        if bytes == 0 || limit == 0 {
            return;
        }
        let root = depth == self.depth;
        let limit = if root { ROOT_ITEMS } else { limit };
        let unknown = if offset == 0 {
            self.unknown.get(&folder).copied().unwrap_or(0)
        } else {
            0
        };
        let mut rest = bytes - unknown;
        for &id in self.children(folder)[offset..].iter().take(limit) {
            let size = self.report.nodes[id].bytes;
            // Children are sorted by descending weight. Keep at least one real
            // item so that zooming into the tail always makes progress.
            if size == 0
                || (!root
                    && tiles.len() > start
                    && area.width * area.height * (size as f32 / bytes as f32) < 1.)
            {
                break;
            }
            tiles.push(Tile::new(Target::Entry(id), size));
            rest -= size;
        }
        if rest > 0 {
            let others = Region {
                folder,
                start: offset + (tiles.len() - start),
                bytes: rest,
            };
            tiles.push(Tile::new(Target::Others(others), rest));
        }
        if unknown > 0 {
            tiles.push(Tile::new(Target::Unknown(folder), unknown));
        }
        let items = &mut tiles[start..];
        items.sort_by_key(|t| std::cmp::Reverse(t.bytes));
        if root {
            // Preserve the original flat map's 2.5:1 coordinate space exactly.
            partition(
                items,
                bytes,
                Rect {
                    width: 1.,
                    height: 1.,
                    ..Rect::default()
                },
                2.5,
            );
            for tile in items {
                tile.rect.x *= area.width;
                tile.rect.y *= area.height;
                tile.rect.width *= area.width;
                tile.rect.height *= area.height;
            }
        } else {
            partition(items, bytes, area, 1.);
        }
        if depth <= 1 {
            return;
        }
        // All siblings are fixed before any folder gets to spend the remaining budget.
        for ix in start..tiles.len() {
            let tile = tiles[ix];
            if let Target::Entry(id) = tile.target
                && self.report.nodes[id].kind == Kind::Folder
                && let Some(inner) = tile.rect.inset()
            {
                let before = tiles.len();
                self.fill(self.region(id), inner, depth - 1, tiles);
                tiles[ix].expanded = tiles.len() > before;
            }
        }
    }
}

// Split the longer axis near half the bytes, keeping each tile's area proportional.
fn partition(tiles: &mut [Tile], total: u64, rect: Rect, aspect: f32) {
    if tiles.len() == 1 {
        tiles[0].rect = rect;
        return;
    }
    if tiles.is_empty() || total == 0 {
        return;
    }
    let mut split = 1;
    let mut left = tiles[0].bytes;
    while split < tiles.len() - 1 {
        let next = left + tiles[split].bytes;
        if next.abs_diff(total - next) >= left.abs_diff(total - left) {
            break;
        }
        left = next;
        split += 1;
    }
    let ratio = (left as f64 / total as f64) as f32;
    let (a, b) = if rect.width * aspect >= rect.height {
        let width = rect.width * ratio;
        (
            Rect { width, ..rect },
            Rect {
                x: rect.x + width,
                width: rect.width - width,
                ..rect
            },
        )
    } else {
        let height = rect.height * ratio;
        (
            Rect { height, ..rect },
            Rect {
                y: rect.y + height,
                height: rect.height - height,
                ..rect
            },
        )
    };
    let (first, rest) = tiles.split_at_mut(split);
    partition(first, left, a, aspect);
    partition(rest, total - left, b, aspect);
}
