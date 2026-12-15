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
        Map { view: &view }.fill(view.viewport, area, view.depth, MAX_TILES, &mut tiles);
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
    fn fill(&self, region: Region, area: Rect, depth: u8, budget: usize, tiles: &mut Vec<Tile>) {
        let start = tiles.len();
        let Region {
            folder,
            start: offset,
            bytes,
        } = region;
        if bytes == 0 || budget == 0 {
            return;
        }
        let root = depth == self.view.depth;
        let unknown = if offset == 0 {
            self.node(folder).unknown.min(bytes)
        } else {
            0
        };
        let mut rest = bytes - unknown;
        // Keep room for a grouped tail and unknown bytes. A folder with
        // just one child can still expand into its last available slot.
        let slots = budget - usize::from(unknown > 0);
        let limit = if root { ROOT_ITEMS } else { slots };
        let mut has_folders = false;
        for index in offset..offset.saturating_add(limit) {
            // SAFETY: the host lends an immutable snapshot during this call.
            let id = unsafe { (self.view.child)(self.view.context, folder, index) };
            if id == usize::MAX {
                break;
            }
            let child = self.node(id);
            let size = child.bytes;
            let used = tiles.len() - start;
            // Children are sorted by descending weight. Keep at least one real
            // item so that zooming into the tail always makes progress.
            if size == 0
                || size > rest
                || (used + 1 == slots && size < rest)
                // In a dense mixed directory keep room below its largest
                // folders. Hundreds of tiny files otherwise hide all of them.
                || (!root && depth > 1 && has_folders && used >= slots.div_ceil(3) && size < rest)
                || (!root
                    && tiles.len() > start
                    && area.width * area.height * (size as f32 / bytes as f32) < 1.)
            {
                break;
            }
            tiles.push(Tile::new(Target::Entry(id), size));
            has_folders |= child.folder;
            rest -= size;
        }
        if rest > 0 && start == tiles.len() && slots <= 1 {
            return;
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
        if depth <= 1 || !has_folders {
            return;
        }
        // Divide the remaining tile budget among visible siblings by area,
        // with a small minimum even for the last branch. Unused slots from
        // a sparse branch flow to the remaining ones. This also applies
        // within a zoomed subtree.
        let mut folders = Vec::new();
        for (ix, tile) in tiles.iter().enumerate().skip(start) {
            if let Target::Entry(id) = tile.target
                && self.node(id).folder
                && let Some(inner) = tile.rect.inset()
            {
                folders.push((ix, id, inner));
            }
        }
        let mut weight: u64 = folders.iter().map(|(ix, _, _)| tiles[*ix].bytes).sum();
        let mut count = folders.len();
        for (ix, folder, inner) in folders {
            let bytes = tiles[ix].bytes;
            let before = tiles.len();
            let remaining = budget - (before - start);
            let base = (remaining / count).min(3);
            let extra = (remaining - base * count) as u128 * u128::from(bytes) / u128::from(weight);
            self.fill(
                Region {
                    folder,
                    start: 0,
                    bytes,
                },
                inner,
                depth - 1,
                base + extra as usize,
                tiles,
            );
            tiles[ix].expanded = tiles.len() > before;
            count -= 1;
            weight -= bytes;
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
