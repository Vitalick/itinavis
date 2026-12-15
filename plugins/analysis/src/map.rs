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

#[test]
fn dense_early_folders_do_not_hide_their_peers_or_the_second_half_after_zoom() {
    // Four similar projects. Each has two builds, both containing an
    // assets folder with hundreds of files and a deeply nested directory.
    struct Projects;
    impl Snapshot for Projects {
        fn node(&self, id: usize) -> Node {
            let bytes = match id {
                0 => 8 * 1024,
                1..=4 => 2 * 1024,
                5..=20 => 1024,
                21..=60 => 512,
                _ => 1,
            };
            Node {
                bytes,
                unknown: 0,
                folder: id <= 52,
            }
        }
        fn child(&self, folder: usize, index: usize) -> Option<usize> {
            match folder {
                0 if index < 4 => Some(index + 1),
                1..=4 if index < 2 => Some(5 + (folder - 1) * 2 + index),
                5..=52 if index == 0 => Some(folder + 8),
                13..=20 if index <= 512 => Some(60 + (folder - 13) * 512 + index),
                _ => None,
            }
        }
    }

    for folder in [0, 3] {
        let region = Region {
            folder,
            start: 0,
            bytes: Projects.node(folder).bytes,
        };
        let tiles = layout(&Projects, region, 120., 96., MAX_DEPTH);
        assert!(tiles.len() <= MAX_TILES);
        let expanded = |id| {
            tiles
                .iter()
                .any(|t| t.target == Target::Entry(id) && t.expanded)
        };
        if folder == 0 {
            assert!((1..=4).all(expanded));
        }
        let builds = if folder == 0 { 5..=12 } else { 9..=10 };
        for id in builds {
            assert!(expanded(id), "missing build {id}");
            assert!(expanded(id + 8), "missing assets in build {id}");
            assert!(expanded(id + 16), "missing subfolder in build {id}");
            let sum = tiles
                .iter()
                .filter_map(|t| match t.target {
                    Target::Others(r) if r.folder == id + 8 => Some(t.bytes),
                    Target::Entry(n) if n == id + 16 || (n > 60 && (n - 61) / 512 == id - 5) => {
                        Some(t.bytes)
                    }
                    _ => None,
                })
                .sum::<u64>();
            assert_eq!(sum, 1024);
        }
    }
}
