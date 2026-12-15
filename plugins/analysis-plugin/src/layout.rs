//! Lay out only the visible part of a scan. Coordinates are in rems.
use crate::api::{
    Layout, MAX_DEPTH, MAX_TILES, Node, ROOT_ITEMS, Rect, Region, Target, Tile, View,
};

const _: Layout = itinavis_analysis_layout_v1;

/// # Safety
/// The caller lends a snapshot with valid callbacks and a writable output
/// array of at least capacity tiles. The two must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_analysis_layout_v1(
    view: View,
    output: *mut Tile,
    capacity: usize,
) -> usize {
    if output.is_null()
        || view.context.is_null()
        || !(1..=MAX_DEPTH).contains(&view.depth)
        || !view.width.is_finite()
        || !view.height.is_finite()
        || view.width <= 0.
        || view.height <= 0.
    {
        return 0;
    }
    let area = Rect {
        width: view.width,
        height: view.height,
        ..Rect::default()
    };
    let tiles = std::panic::catch_unwind(|| {
        let mut tiles = Vec::new();
        Map { view: &view }.fill(view.viewport, area, view.depth, &mut tiles);
        tiles
    })
    .unwrap_or_default();
    if tiles.len() > capacity {
        return 0;
    }
    // SAFETY: output is large enough, distinct from the module's private
    // storage and valid until return. Tiles are plain copyable values.
    unsafe { output.copy_from_nonoverlapping(tiles.as_ptr(), tiles.len()) };
    tiles.len()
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

struct Map<'a> {
    view: &'a View,
}

impl Map<'_> {
    fn node(&self, id: usize) -> Node {
        // SAFETY: the host lends this context to its accessors for this call.
        unsafe { (self.view.node)(self.view.context, id) }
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
        let root = depth == self.view.depth;
        let limit = if root { ROOT_ITEMS } else { limit };
        let unknown = if offset == 0 {
            self.node(folder).unknown.min(bytes)
        } else {
            0
        };
        let mut rest = bytes - unknown;
        for index in offset..offset.saturating_add(limit) {
            // SAFETY: the host lends an immutable snapshot during this call.
            let id = unsafe { (self.view.child)(self.view.context, folder, index) };
            if id == usize::MAX {
                break;
            }
            let size = self.node(id).bytes;
            // Children are sorted by descending weight. Keep at least one real
            // item so that zooming into the tail always makes progress.
            if size == 0
                || size > rest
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
                && self.node(id).folder
                && let Some(inner) = tile.rect.inset()
            {
                let before = tiles.len();
                self.fill(
                    Region {
                        folder: id,
                        start: 0,
                        bytes: tile.bytes,
                    },
                    inner,
                    depth - 1,
                    tiles,
                );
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
