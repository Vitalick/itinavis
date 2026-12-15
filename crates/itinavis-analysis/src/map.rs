//! Synchronous treemap adapter. The snapshot stays in its original owner.
#[path = "../../../sdk/native/analysis.rs"]
mod api;
#[path = "../../../sdk/native/analysis_export.rs"]
pub mod export;
use api::{LAYOUT_SYMBOL, Layout, MAX_TILES, View};
pub use api::{MAX_DEPTH, Node, ROOT_ITEMS, Rect, Region, Target, Tile};
use itinavis_plugins::{Plugin, native_symbol};
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
};

pub trait Snapshot {
    fn node(&self, id: usize) -> Node;
    fn child(&self, folder: usize, index: usize) -> Option<usize>;
}

unsafe extern "C" fn node<S: Snapshot>(context: *const c_void, id: usize) -> Node {
    // SAFETY: layout lends an immutable S until the synchronous call returns.
    let snapshot = unsafe { &*context.cast::<S>() };
    catch_unwind(AssertUnwindSafe(|| snapshot.node(id))).unwrap_or_default()
}

unsafe extern "C" fn child<S: Snapshot>(
    context: *const c_void,
    folder: usize,
    index: usize,
) -> usize {
    // SAFETY: layout lends an immutable S until the synchronous call returns.
    let snapshot = unsafe { &*context.cast::<S>() };
    catch_unwind(AssertUnwindSafe(|| snapshot.child(folder, index)))
        .ok()
        .flatten()
        .unwrap_or(usize::MAX)
}

pub fn layout<S: Snapshot>(
    snapshot: &S,
    viewport: Region,
    width: f32,
    height: f32,
    depth: u8,
) -> Vec<Tile> {
    // SAFETY: the retained analysis module implements the SDK v1 layout ABI.
    let Some(run) = (unsafe { native_symbol::<Layout>(Plugin::Analysis, LAYOUT_SYMBOL) }) else {
        return Vec::new();
    };
    let view = View {
        viewport,
        width,
        height,
        depth,
        context: std::ptr::from_ref(snapshot).cast(),
        node: node::<S>,
        child: child::<S>,
    };
    let mut tiles = Vec::with_capacity(MAX_TILES);
    // SAFETY: the immutable snapshot and unique output buffer remain valid
    // until return. The module writes at most MAX_TILES initialized values.
    let count = unsafe { run(view, tiles.as_mut_ptr(), MAX_TILES) };
    if count <= MAX_TILES {
        // SAFETY: count is the initialized prefix written by the module.
        unsafe { tiles.set_len(count) };
    }
    tiles
}

#[test]
fn large_snapshots_only_expose_the_visible_prefix_and_zoomed_children() {
    use std::cell::Cell;
    struct Million(Cell<usize>);
    impl Snapshot for Million {
        fn node(&self, id: usize) -> Node {
            Node {
                bytes: if id == 0 { 1_000_000 } else { 1 },
                unknown: 0,
                folder: id == 0,
            }
        }
        fn child(&self, folder: usize, index: usize) -> Option<usize> {
            self.0.set(self.0.get() + 1);
            (folder == 0 && index < 1_000_000).then_some(index + 1)
        }
    }
    let tree = Million(Cell::new(0));
    let mut viewport = Region {
        folder: 0,
        start: 0,
        bytes: 1_000_000,
    };
    for pass in 1..=2 {
        let tiles = layout(&tree, viewport, 52., 16., 4);
        assert_eq!(tiles.len(), ROOT_ITEMS + 1);
        assert_eq!(tiles.iter().map(|t| t.bytes).sum::<u64>(), viewport.bytes);
        assert_eq!(tree.0.get(), pass * ROOT_ITEMS);
        assert!(
            tiles
                .iter()
                .any(|t| t.target == Target::Entry(viewport.start + 1))
        );
        let Target::Others(tail) = tiles[0].target else {
            panic!("missing grouped tail")
        };
        assert_eq!(tail.start, pass * ROOT_ITEMS);
        viewport = tail;
    }
}
