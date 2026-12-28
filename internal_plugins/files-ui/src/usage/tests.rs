use super::{FilePane, PaneOptions, SizeMap, SpaceAnalysis, Target, Tile, layout, open};
use crate::FolderSpace;
use gpui_kit::{AppContext, TestAppContext, point, px, size, test::TestWindowExt};
use itinavis_analysis::{Analyzer, FolderSize, Node, Report, Scan};
use itinavis_files::{Entry, FileSource, Kind, Location};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
};

#[derive(Default)]
struct Source {
    calls: AtomicUsize,
    scans: AtomicUsize,
    linked: AtomicBool,
    denied: AtomicBool,
    hidden: AtomicBool,
    system: AtomicBool,
}

fn measure_settings() -> PaneOptions {
    PaneOptions {
        folder_space: FolderSpace::Measure,
        ..Default::default()
    }
}

impl FileSource for Source {
    fn is_remote(&self) -> bool {
        true
    }

    fn is_link(&self, path: &Path) -> io::Result<bool> {
        Ok(path.ends_with("A") && self.linked.load(Relaxed))
    }

    fn list_tree(&self, path: &Path) -> io::Result<Vec<Entry>> {
        self.scans.fetch_add(1, Relaxed);
        if path.ends_with("C") && self.denied.load(Relaxed) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.list(path)
    }

    fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
        self.calls.fetch_add(1, Relaxed);
        let folder = |s| Entry::posix(path.join(s), Kind::Folder, None);
        let file = |s, bytes| Entry::posix(path.join(s), Kind::File, Some(bytes));
        if path.ends_with("root") {
            Ok(vec![folder("A"), file("B", 400), file("zero", 0)])
        } else if path.ends_with("A") {
            let mut child = folder("C");
            child.hidden = self.hidden.load(Relaxed);
            child.system = self.system.load(Relaxed);
            Ok(vec![file("big", 450), child])
        } else if path.ends_with("C") {
            Ok(vec![file("big", 100), file("little", 50)])
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        panic!("map interactions must not read file contents")
    }
}

fn root(source: Arc<Source>) -> Location {
    Location {
        source,
        path: "/root".into(),
    }
}

fn id(map: &SizeMap, path: &str) -> usize {
    (1..map.report.nodes.len())
        .find(|&id| map.report.path_below(map.root, id) == Path::new(path))
        .unwrap()
}

#[gpui_kit::test]
fn parent_row_measure_only_counts_the_open_folder_without_marking_it(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| FilePane::new(root(Arc::default()), measure_settings(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.on_parent());
        p.measure(cx);
        assert!(p.measurement_pending(Path::new("/root")));
        p.measure(cx);
        assert!(!p.measurement_pending(Path::new("/root")));
        p.measure(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.current_folder_entry().size, Some(1000));
        assert!(!p.has_selection());
        assert!(p.on_parent());
    });
}

#[gpui_kit::test]
fn detached_maps_follow_a_pending_measurement_and_share_a_parent_scan(cx: &mut TestAppContext) {
    use crate::activity::Status;
    let source = Arc::new(Source::default());
    let pane = cx.new(|cx| FilePane::new(root(source.clone()), measure_settings(), cx));
    cx.run_until_parked();
    let selected = pane.update(cx, |p, cx| {
        p.step(1, cx);
        p.measure(cx);
        let owner = cx.weak_entity();
        cx.new(|cx| SpaceAnalysis::new(p, owner, true, cx))
    });
    cx.run_until_parked();
    assert_eq!(source.scans.load(Relaxed), 2);
    cx.update(|cx| {
        assert_eq!(selected.read(cx).status(), Status::Done);
        assert!(selected.read(cx).summary().contains("600"));
    });
    let (a, b) = pane.update(cx, |p, cx| {
        let owner = cx.weak_entity();
        let a = cx.new(|cx| SpaceAnalysis::new(p, owner.clone(), false, cx));
        let b = cx.new(|cx| SpaceAnalysis::new(p, owner, false, cx));
        (a, b)
    });
    cx.run_until_parked();
    // Only the parent listing is missing. Both requests consume one worker.
    assert_eq!(source.scans.load(Relaxed), 3);
    cx.update(|cx| {
        for result in [&a, &b] {
            assert_eq!(result.read(cx).status(), Status::Done);
            assert!(result.read(cx).summary().contains("1000"));
        }
    });
    pane.update(cx, |p, cx| {
        assert!(!p.map_open());
        assert_eq!(p.folder.path, Path::new("/root"));
        assert!(p.current().unwrap().path.ends_with("A"));
        p.toggle_map(cx);
        assert!(p.scan.is_none());
        assert_eq!(p.map.as_ref().unwrap().viewport().bytes, 1000);
    });
    assert_eq!(source.scans.load(Relaxed), 3);
}

#[gpui_kit::test]
fn background_analysis_feeds_space_and_refresh_rejects_stale_results(cx: &mut TestAppContext) {
    use crate::activity::Status;
    for selected in [true, false] {
        let source = Arc::new(Source::default());
        let pane = cx.new(|cx| FilePane::new(root(source.clone()), measure_settings(), cx));
        cx.run_until_parked();
        let analysis = pane.update(cx, |p, cx| {
            p.step(1, cx);
            let owner = cx.weak_entity();
            let view = cx.new(|cx| SpaceAnalysis::new(p, owner, selected, cx));
            p.measure(cx);
            assert!(p.scan.is_some());
            view
        });
        cx.run_until_parked();
        assert_eq!(source.scans.load(Relaxed), if selected { 2 } else { 3 });
        cx.update(|cx| {
            assert_eq!(analysis.read(cx).status(), Status::Done);
            let p = pane.read(cx);
            assert!(p.scan.is_none());
            assert_eq!(p.current().unwrap().size, Some(600));
            assert!(!p.map_open());
        });
        let stale = pane.update(cx, |p, cx| {
            let location = p.folder.clone();
            p.invalidate_sizes(&location, cx);
            let owner = cx.weak_entity();
            let view = cx.new(|cx| SpaceAnalysis::new(p, owner, selected, cx));
            p.measure(cx);
            // A measurement of A can be borrowing its parent's worker.
            // In that case even a change in B invalidates the borrowed tree.
            let changed = if selected {
                location
            } else {
                location.at("/root/B".into())
            };
            p.invalidate_sizes(&changed, cx);
            view
        });
        cx.run_until_parked();
        cx.update(|cx| {
            // The old window is a historical report, never a new live size.
            assert_eq!(stale.read(cx).status(), Status::Done);
            let p = pane.read(cx);
            assert!(p.scan.is_none());
            assert_eq!(p.current().unwrap().size, None);
            assert!(p.snapshots.get(&p.folder.at("/root/A".into())).is_none());
        });
    }
}

#[gpui_kit::test]
fn joined_measurement_opens_the_map_for_the_visible_folder(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let pane = cx.new(|cx| FilePane::new(root(source.clone()), measure_settings(), cx));
    cx.run_until_parked();
    let _analysis = pane.update(cx, |p, cx| {
        p.step(1, cx);
        let owner = cx.weak_entity();
        let view = cx.new(|cx| SpaceAnalysis::new(p, owner, false, cx));
        p.measure(cx);
        p.toggle_map(cx);
        view
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let p = pane.read(cx);
        assert_eq!(p.current().unwrap().size, Some(600));
        assert_eq!(p.map.as_ref().unwrap().viewport().bytes, 1000);
    });
    assert_eq!(source.scans.load(Relaxed), 3);
}

#[gpui_kit::test]
async fn space_dialog_preserves_zoom_and_selection_across_background_and_rechecks_reveal(
    cx: &mut TestAppContext,
) {
    use gpui_kit::component::WindowExt;
    let source = Arc::new(Source::default());
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = root(source.clone());
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1120.), px(840.)));
    cx.run_until_parked();
    let action = |cx: &mut TestAppContext, action: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match action {
                "row" => win.double_click(("space-row", 0usize), cx),
                "resize" => {
                    assert!(win.try_find("job-expand").is_none());
                    win.press("ctrl-shift-enter", cx);
                }
                "restore" => win.click(("job-item", 0usize), cx),
                "query" => win.input("little", cx),
                "result" => {
                    let pane = pane.read(cx);
                    let (report, _) = pane.snapshots.get(&pane.folder).unwrap();
                    let index = report
                        .nodes
                        .iter()
                        .position(|node| node.name == "little")
                        .unwrap();
                    win.click(("result", index), cx);
                }
                _ => win.click(action, cx),
            }
        })
        .unwrap();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
    };
    action(cx, "size-map");
    assert_eq!(source.scans.load(Relaxed), 0);
    action(cx, "activity.current");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("space-row", 0usize), cx);
        win.render_frame(cx);
        win.press("shift-f10", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("popup-menu").is_some());
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    action(cx, "row");
    let small = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.has_active_dialog(cx));
            assert!(
                win.find(("space-row", 0usize))
                    .label()
                    .unwrap()
                    .contains("big")
            );
            win.find("space-map").bounds().size
        })
        .unwrap();
    action(cx, "resize");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let large = win.find("space-map").bounds().size;
        assert!(large.width > small.width && large.height > small.height);
    })
    .unwrap();
    action(cx, "resize");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("space-map").bounds().size, small);
    })
    .unwrap();
    action(cx, "job-hide");
    pane.update(cx, |p, _| {
        assert!(!p.map_open() && p.on_parent());
        assert_eq!(p.folder.path, Path::new("/root"));
    });
    action(cx, "size-map");
    action(cx, "restore");
    assert_eq!(source.scans.load(Relaxed), 3);
    let before = source.calls.load(Relaxed);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            win.find(("space-row", 0usize))
                .label()
                .unwrap()
                .contains("big")
        );
        assert!(win.find("map-depth").visible());
    })
    .unwrap();
    for key in ["map-search", "query", "snapshot-run", "result"] {
        action(cx, key);
    }
    assert_eq!(source.calls.load(Relaxed), before);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let row = win.find(("space-row", 1usize));
        assert!(row.label().unwrap().contains("little"));
        assert_eq!(row.selected(), Some(true));
        assert!(pane.read(cx).on_parent());
    })
    .unwrap();
    source.linked.store(true, Relaxed);
    action(cx, "space-reveal");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        assert!(pane.read(cx).on_parent());
    })
    .unwrap();
    source.linked.store(false, Relaxed);
    action(cx, "space-reveal");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        assert_eq!(
            pane.read(cx).current().unwrap().path,
            Path::new("/root/A/C/little")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn folder_preview_counts_first_and_builds_a_tree_only_on_request(cx: &mut TestAppContext) {
    use gpui_kit::{Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div};
    struct Preview(Entity<FilePane>);
    impl Render for Preview {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .children(FilePane::folder_preview(&self.0, cx))
        }
    }
    let source = Arc::new(Source::default());
    let pane = cx.new(|cx| FilePane::new(root(source.clone()), PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| p.step(1, cx));
    let owner = pane.clone();
    let (window, _preview) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| {
                    cx.observe(&owner, |_, _, cx| cx.notify()).detach();
                    Preview(owner)
                })
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(source.scans.load(Relaxed), 0);
        assert!(win.try_find("folder-details").is_none());
        win.click("folder-measure", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let report = pane.update(cx, |p, _| {
        assert_eq!(p.current().unwrap().size, Some(600));
        assert!(p.marked.is_empty());
        let folder = p.folder.at("/root/A".into());
        assert!(p.snapshots.get(&folder).is_none());
        p.snapshots.total(&folder).unwrap()
    });
    assert!(report.nodes.is_empty());
    assert_eq!(source.scans.load(Relaxed), 2);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("folder-details", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.folder.path, Path::new("/root/A"));
        assert!(p.on_parent());
        let map = p.map.as_ref().unwrap();
        assert!(!Arc::ptr_eq(&report, &map.report));
        assert_eq!(map.viewport().bytes, 600);
    });
    assert_eq!(source.scans.load(Relaxed), 4);
}

#[gpui_kit::test]
fn totals_and_detailed_maps_are_cached_separately(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let pane = cx.new(|cx| FilePane::new(root(source.clone()), measure_settings(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(1, cx);
        p.measure(cx);
    });
    cx.run_until_parked();
    assert_eq!(source.scans.load(Relaxed), 2);
    pane.update(cx, |p, cx| {
        assert_eq!(p.current().unwrap().size, Some(600));
        p.measure(cx);
        assert!(p.scan.is_none());
        p.open(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.entries[0].size, None);
        p.toggle_map(cx);
        assert!(p.scan.is_some());
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.entries[0].size, Some(150));
        assert!(p.scan.is_none());
        let report = p.map.as_ref().unwrap().report.clone();
        p.toggle_map(cx);
        p.toggle_map(cx);
        assert!(Arc::ptr_eq(&report, &p.map.as_ref().unwrap().report));
        p.parent(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.current().unwrap().size, Some(600));
        p.toggle_map(cx);
    });
    cx.run_until_parked();
    // The parent itself needed one listing. Neither A nor C was scanned again.
    assert_eq!(source.scans.load(Relaxed), 5);
    let duplicate = cx.new(|cx| {
        let mut tab = FilePane::new(root(source.clone()), PaneOptions::default(), cx);
        tab.inherit_sizes(pane.read(cx));
        tab
    });
    cx.run_until_parked();
    duplicate.update(cx, |tab, cx| {
        assert!(tab.on_parent());
        tab.toggle_map(cx);
        assert!(tab.scan.is_none());
        assert!(Arc::ptr_eq(
            &tab.map.as_ref().unwrap().report,
            &pane.read(cx).map.as_ref().unwrap().report
        ));
    });
    let report = pane.update(cx, |p, cx| {
        let map = p.map.as_ref().unwrap();
        assert_eq!(map.viewport().bytes, 1000);
        let report = map.report.clone();
        p.toggle_map(cx);
        p.measure(cx);
        assert!(p.scan.is_none());
        p.history(false, cx);
        report
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root/A"));
        p.toggle_map(cx);
        let map = p.map.as_ref().unwrap();
        assert!(Arc::ptr_eq(&report, &map.report));
        assert_eq!(map.viewport().bytes, 600);
        let c = id(map, "C");
        p.pick_tile(Target::Entry(c), true, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root/A/C"));
        p.toggle_map(cx);
        let map = p.map.as_ref().unwrap();
        assert_eq!(map.viewport().bytes, 150);
        let file = id(map, "little");
        p.pick_tile(Target::Entry(file), true, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.selected_file_path(), Some(Path::new("/root/A/C/little")));
    });
    assert_eq!(source.scans.load(Relaxed), 5);
}

#[gpui_kit::test]
fn incomplete_measurements_keep_their_warning_and_retry_after_refresh(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    source.denied.store(true, Relaxed);
    let pane = cx.new(|cx| FilePane::new(root(source.clone()), measure_settings(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(1, cx);
        p.measure(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.current().unwrap().size, Some(450));
        assert!(p.partial.is_some());
        assert!(p.size_state(p.current().unwrap()).unwrap().starts_with('≥'));
        p.toggle_map(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.toggle_map(cx);
        p.toggle_map(cx);
        assert_eq!(source.scans.load(Relaxed), 5);
        assert_eq!(p.map.as_ref().unwrap().viewport().bytes, 850);
        let report = &p.partial.as_ref().unwrap().report;
        assert_eq!(report.progress.skipped, 1);
        assert_eq!(report.issues[0].path, Path::new("/root/A/C"));
        p.open(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root/A"));
        assert!(p.partial.is_some());
        p.parent(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.current().unwrap().size, Some(450));
        assert!(p.partial.is_some());
        assert_eq!(source.scans.load(Relaxed), 5);
        source.denied.store(false, Relaxed);
        p.reload(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| p.toggle_map(cx));
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert!(p.partial.is_none());
        assert_eq!(p.map.as_ref().unwrap().viewport().bytes, 1000);
    });
}

#[gpui_kit::test]
fn pending_measurement_can_feed_a_map_but_cancelled_and_stale_results_cannot(
    cx: &mut TestAppContext,
) {
    let source = Arc::new(Source::default());
    let pane = cx.new(|cx| FilePane::new(root(source.clone()), measure_settings(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(1, cx);
        p.measure(cx);
        let cancelled = p.scan.as_ref().unwrap().scan.clone();
        p.measure(cx);
        assert!(cancelled.is_cancelled());
        p.measure(cx);
        let running = p.scan.as_ref().unwrap().scan.clone();
        p.toggle_map(cx);
        assert!(!running.is_cancelled());
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.map.is_some());
        assert_eq!(source.scans.load(Relaxed), 3);
        p.invalidate_sizes(&root(Arc::default()), cx);
        assert!(p.map.is_some());
        p.invalidate_sizes(&p.folder.at("/root/A/C".into()), cx);
        assert!(!p.map_open());
        assert_eq!(p.current().unwrap().size, None);
        p.toggle_map(cx);
        assert!(p.scan.is_some());
        p.reload(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(!p.map_open());
        assert_eq!(p.current().unwrap().size, None);
        p.toggle_map(cx);
        assert!(p.scan.is_some());
    });
    cx.run_until_parked();
    assert_eq!(source.scans.load(Relaxed), 6);
    pane.update(cx, |p, cx| p.reload(cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.current().unwrap().size, None);
        p.measure(cx);
        assert!(p.scan.is_some());
    });
    cx.run_until_parked();
    assert_eq!(source.scans.load(Relaxed), 8);
}

#[test]
fn nested_areas_preserve_the_flat_bounds_and_divide_only_the_available_interior() {
    let root = root(Arc::default());
    let report = FolderSize.breakdown(&root, &Scan::default()).unwrap();
    let mut map = SizeMap::new(
        &root.source.list(&root.path).unwrap(),
        Arc::new(report),
        0,
        PaneOptions::default(),
    );
    assert_eq!(map.viewport().bytes, 1000);
    for (width, height) in [(52., 16.), (18., 22.), (32., 12.)] {
        map.depth = 1;
        let flat = map.layout(width, height);
        map.depth = 4;
        let tiles = map.layout(width, height);
        assert_eq!(flat.len(), 2);
        assert_eq!(tiles.len(), 6);
        assert_eq!(flat[0].rect, tiles[0].rect);
        assert_eq!(flat[1].rect, tiles[1].rect);
        assert!((tiles[0].rect.width / width - 0.6).abs() < 0.00001);
        let bounds = |path| {
            tiles
                .iter()
                .find(|t| t.target == Target::Entry(id(&map, path)))
                .unwrap()
                .rect
        };
        for (parent, child, fraction) in [
            ("A", "A/big", 0.75),
            ("A", "A/C", 0.25),
            ("A/C", "A/C/big", 2. / 3.),
            ("A/C", "A/C/little", 1. / 3.),
        ] {
            let area = bounds(parent).inset().unwrap();
            let child = bounds(child);
            assert!(child.x >= area.x && child.y >= area.y);
            assert!(child.x + child.width <= area.x + area.width + 0.00001);
            assert!(child.y + child.height <= area.y + area.height + 0.00001);
            let share = child.width * child.height / (area.width * area.height);
            assert!((share - fraction).abs() < 0.00001);
        }
    }
    let before = map.layout(52., 16.);
    for (path, bytes) in [("A/big", 400), ("A/C", 200), ("A/C/big", 150)] {
        let id = id(&map, path);
        Arc::get_mut(&mut map.report).unwrap().nodes[id].bytes = bytes;
    }
    let after = map.layout(52., 16.);
    assert_eq!(before[0].rect, after[0].rect);
    assert_eq!(before[1].rect, after[1].rect);
}

#[test]
fn filtered_grouped_and_unaccounted_bytes_stay_in_their_own_folder() {
    let mut report = Report::default();
    report.nodes.push(Node {
        name: "root".into(),
        parent: None,
        kind: Kind::Folder,
        hidden: false,
        system: false,
        modified: None,
        bytes: 5150,
        children: (1..=90).collect(),
        complete: false,
    });
    let entries: Vec<_> = (1..=90)
        .map(|id| {
            let kind = if id == 1 { Kind::Folder } else { Kind::File };
            let name = format!("entry-{id}");
            report.nodes.push(Node {
                name: name.clone().into(),
                parent: Some(0),
                kind,
                hidden: false,
                system: false,
                modified: None,
                bytes: if id == 1 { 5010 } else { 1 },
                children: if id == 1 {
                    (91..=5090).collect()
                } else {
                    vec![]
                },
                complete: id != 1,
            });
            Entry::posix(PathBuf::from(name), kind, None)
        })
        .collect();
    report.nodes.extend((0..5000).map(|id| Node {
        name: format!("small-{id}").into(),
        parent: Some(1),
        kind: Kind::File,
        hidden: false,
        system: false,
        modified: None,
        bytes: 1,
        children: vec![],
        complete: true,
    }));
    report.progress.bytes = 5150;
    let mut map = SizeMap::new(&entries, Arc::new(report), 0, PaneOptions::default());
    let tiles = map.layout(50., 14.);
    assert!(tiles.len() <= 256);
    let root = &tiles[..layout::ROOT_ITEMS + 2];
    assert_eq!(root.iter().map(|t| t.bytes).sum::<u64>(), 5150);
    let unknown = |folder| {
        tiles
            .iter()
            .find(|t| t.target == Target::Unknown(folder))
            .unwrap()
            .bytes
    };
    assert_eq!(unknown(0), 51);
    assert_eq!(unknown(1), 10);
    let group = |tiles: &[Tile]| {
        tiles
            .iter()
            .find_map(|t| match t.target {
                Target::Others(r) => Some(r),
                _ => None,
            })
            .unwrap()
    };
    let children = &tiles[root.len()..];
    assert_eq!(children.iter().map(|t| t.bytes).sum::<u64>(), 5010);
    assert_eq!(group(children).folder, 1);
    let tail = group(root);
    assert_eq!(tail.bytes, 66);
    map.zoom_in(Target::Others(tail));
    assert_eq!(map.layout(12., 8.).iter().map(|t| t.bytes).sum::<u64>(), 66);
    map.update(&entries[..1], PaneOptions::default());
    let filtered = map.layout(50., 14.);
    assert_eq!(group(&filtered).bytes, 89);
    assert_eq!(filtered[0].rect, tiles[0].rect);
    map.update(&[], PaneOptions::default());
    let hidden = map.layout(50., 14.);
    assert_eq!(group(&hidden).bytes, 5099);
    assert_eq!(hidden.iter().map(|t| t.bytes).sum::<u64>(), 5150);
}

#[test]
fn empty_and_summary_only_reports_do_not_invent_entries() {
    let mut report = Report::default();
    assert!(
        SizeMap::new(&[], Arc::default(), 0, PaneOptions::default())
            .layout(40., 15.)
            .is_empty()
    );
    report.progress.bytes = 80;
    let tiles = SizeMap::new(&[], Arc::new(report), 0, PaneOptions::default()).layout(40., 15.);
    assert_eq!(tiles.len(), 1);
    assert_eq!(tiles[0].target, Target::Unknown(0));
    assert_eq!(tiles[0].bytes, 80);
}

#[test]
fn rejects_links_and_parent_paths_before_opening_a_nested_file() {
    let source = Arc::new(Source::default());
    let root = root(source.clone());
    source.linked.store(true, Relaxed);
    for path in ["A/C/big", "../C/big"] {
        assert!(
            open::resolve(
                &root,
                Path::new(path),
                Kind::File,
                false,
                PaneOptions::default(),
                &Default::default()
            )
            .is_err()
        );
    }
    assert_eq!(source.calls.load(Relaxed), 0);
}

#[test]
fn nested_hidden_bytes_stay_inside_their_folder_and_live_attributes_gate_navigation() {
    let source = Arc::new(Source::default());
    let root = root(source.clone());
    let entries = root.source.list(&root.path).unwrap();
    for system in [false, true] {
        source.hidden.store(!system, Relaxed);
        source.system.store(system, Relaxed);
        let report = FolderSize.breakdown(&root, &Scan::default()).unwrap();
        let options = PaneOptions::default();
        let mut map = SizeMap::new(&entries, Arc::new(report), 0, options);
        let a = id(&map, "A");
        let c = id(&map, "A/C");
        let hidden = map.layout(52., 16.);
        assert!(!hidden.iter().any(|t| t.target == Target::Entry(c)));
        let tail = hidden
            .iter()
            .find(|t| matches!(t.target, Target::Others(r) if r.folder == a))
            .unwrap();
        assert_eq!(tail.bytes, 150);
        assert!(map.zoom_target(tail.target).is_none());
        let shown = PaneOptions {
            show_hidden: !system,
            show_system: system,
            ..options
        };
        map.update(&entries, shown);
        let visible = map.layout(52., 16.);
        assert_eq!(hidden[0].rect, visible[0].rect);
        assert!(visible.iter().any(|t| t.target == Target::Entry(c)));
        for (path, kind) in [("A/C", Kind::Folder), ("A/C/little", Kind::File)] {
            let resolve = |options, mask: &str| {
                let mask =
                    crate::filter::Mask::new(mask.to_owned().into(), crate::FilterMode::EXACT);
                open::resolve(&root, Path::new(path), kind, true, options, &mask)
            };
            assert!(resolve(options, "").is_err());
            assert!(resolve(shown, "*.zip").is_err());
            assert!(resolve(shown, "").is_ok());
        }
    }
}

#[gpui_kit::test]
fn changing_the_filter_keeps_visible_targets_and_blocks_stale_selections(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let pane = cx.new(|cx| FilePane::new(root(source.clone()), PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| p.toggle_map(cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        let file = id(p.map.as_ref().unwrap(), "B");
        p.pick_tile(Target::Entry(file), false, cx);
        p.set_mask("B*".into(), cx);
        assert_eq!(p.selected_items()[0].path, Path::new("/root/B"));
        assert!(p.can_move());
        p.set_mask("A*".into(), cx);
        assert!(p.selected_items().is_empty());
        p.clear_filter(cx);
        let nested = id(p.map.as_ref().unwrap(), "A/C/little");
        p.pick_tile(Target::Entry(nested), false, cx);
        p.set_mask("*".into(), cx);
        assert_eq!(
            p.map.as_ref().unwrap().selected_target(p),
            Some(Target::Entry(nested))
        );
        source.hidden.store(true, Relaxed);
        p.open(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.error, Some(itinavis::label("usage.map.filtered")));
        assert_eq!(p.folder.path, Path::new("/root"));
        assert!(!p.has_selection() && p.map_open());
    });
}

#[gpui_kit::test]
fn entering_a_filtered_tile_cannot_open_another_file_and_a_list_choice_leaves_zoom(
    cx: &mut TestAppContext,
) {
    let pane = cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.on_parent());
        p.set_filter_with_mode("?", crate::FilterMode::EXACT, cx);
        p.toggle_map(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        let map = p.map.as_mut().unwrap();
        let folder = id(map, "A/C");
        let file = id(map, "A/C/little");
        map.zoom_in(Target::Entry(folder));
        p.pick_tile(Target::Entry(file), false, cx);
        p.open(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.error, Some(itinavis::label("usage.map.filtered")));
        assert_eq!(p.folder.path, Path::new("/root"));
        assert!(!p.has_selection() && p.selected_file().is_none());
        p.step(1, cx);
        assert_eq!(p.map.as_ref().unwrap().viewport().folder, 0);
        assert_eq!(p.selected_file().unwrap().path, Path::new("/root/B"));
        let nested = id(p.map.as_ref().unwrap(), "A/C");
        p.pick_tile(Target::Entry(nested), true, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.folder.path, Path::new("/root/A/C"));
        assert!(p.on_parent() && p.selected_items().is_empty());
        assert!(!p.map_open());
    });
}

#[gpui_kit::test]
async fn hover_zoom_and_resize_reuse_the_snapshot_and_reveal_rechecks_the_file(
    cx: &mut TestAppContext,
) {
    let source = Arc::new(Source::default());
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let folder = root(source.clone());
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1060.), px(700.)));
    cx.run_until_parked();
    pane.update(cx, |p, cx| p.toggle_map(cx));
    cx.run_until_parked();
    let (a, c, file) = pane.update(cx, |p, _| {
        let map = p.map.as_ref().unwrap();
        assert!(p.on_parent() && map.selected_target(p).is_none());
        (id(map, "A"), id(map, "A/C"), id(map, "A/C/little"))
    });
    let calls = source.calls.load(Relaxed);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.hover(("size-tile", file), cx);
        win.click_at(("size-tile", c), point(px(7.), px(7.)), cx);
        win.click("map-zoom", cx);
    })
    .unwrap();
    pane.update(cx, |p, _| {
        assert_eq!(p.map.as_ref().unwrap().viewport().folder, c);
        assert!(p.current().unwrap().path.ends_with("A"));
        assert!(!p.has_selection() && p.selected_items().is_empty());
    });
    cx.simulate_window_resize(window, size(px(760.), px(480.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("map-back", cx);
        assert!(win.find(("size-tile", a)).visible());
        win.click(("size-tile", file), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(source.calls.load(Relaxed), calls);
    pane.update(cx, |p, cx| {
        assert!(p.current().unwrap().path.ends_with("A"));
        assert_eq!(
            p.map.as_ref().unwrap().selected_target(p),
            Some(Target::Entry(file))
        );
        assert!(!p.has_selection());
        p.sort(true, cx);
        assert!(p.selected_items().is_empty());
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("map-reveal", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert!(!p.map_open());
        assert_eq!(p.current().unwrap().path, Path::new("/root/A/C/little"));
        assert!(p.can_move());
    });
}

#[test]
fn exact_map_bytes_follow_the_locale() {
    assert_eq!(
        super::grouped_bytes(1_610_612_736, false),
        "1,610,612,736 bytes"
    );
    assert_eq!(
        super::grouped_bytes(1_610_612_736, true),
        "1 610 612 736 байт"
    );
    assert_eq!(super::grouped_bytes(123, true), "123 байта");
    assert_eq!(super::grouped_bytes(1, false), "1 byte");
}
