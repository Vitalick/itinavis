use super::{Workspace, bind_keys};
use gpui_kit::{
    AppContext, OperatingSystem, PlatformInfo, PlatformTarget, TestAppContext,
    component::WindowExt, px, size, test::TestWindowExt,
};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

fn assert_report_layout(win: &gpui_kit::Window) {
    let list = win.find("space-list");
    let map = win.find("space-map");
    assert!(list.visible() && map.visible());
    let (list, map) = (list.bounds(), map.bounds());
    assert!(list.bottom() <= map.top(), "list {list:?}, map {map:?}");
    assert_eq!(list.left(), map.left());
    assert_eq!(list.right(), map.right());
}

#[gpui_kit::test]
async fn size_map_restores_the_split_while_the_scan_is_pending(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("sample.txt"), b"sample").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1600.), px(820.)));
    let group = cx
        .update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                w.split(crate::SplitAxis::Columns, win, cx);
                w.group(w.active)
            })
        })
        .unwrap();
    cx.run_until_parked();
    let pane = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let before = win.find(("pane", group)).bounds();
            win.press("ctrl-shift-s", cx);
            before
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("activity.current", cx);
    })
    .unwrap();
    // Let GPUI dispatch the key events before the background scan can finish.
    for (expanded, resize) in [(false, true), (true, true), (false, false)] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(
                win.find("space-run").label(),
                Some(itinavis::label("usage.folder.stop").as_str())
            );
            let current = win.find(("pane", group)).bounds();
            if expanded {
                assert!(current.size.width > pane.size.width);
            } else {
                assert_eq!(current, pane);
            }
            assert_eq!(
                workspace.read(cx).active_pane(cx).activity_expanded(cx),
                expanded
            );
            if resize {
                win.press("ctrl-shift-enter", cx);
            }
        })
        .unwrap();
    }
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("space-map").visible());
        assert!(
            win.find(("space-row", 0usize))
                .label()
                .unwrap()
                .contains("sample.txt")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn tools_share_the_overflowing_strip_with_their_source(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("one.txt"), "one").unwrap();
    std::fs::write(dir.path().join("two.txt"), "two").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(760.), px(750.)));
    cx.run_until_parked();
    let source = cx
        .update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                w.settings.show_tabs = false;
                for _ in 0..7 {
                    w.create_tab(w.active, None, win, cx);
                }
                w.active
            })
        })
        .unwrap();
    cx.run_until_parked();
    let mut tools = Vec::new();
    for action in [
        "down",
        "ctrl-a",
        "ctrl-m",
        "source",
        "ctrl-shift-s",
        "activity.current",
        "source",
        "ctrl-f",
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match action {
                "source" => win.click(("tab", source), cx),
                "activity.current" => win.click(action, cx),
                _ => win.press(action, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
        if matches!(action, "ctrl-m" | "activity.current" | "ctrl-f") {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let w = workspace.read(cx);
                let id = w.active;
                let group = &w.groups[&w.group(source)];
                assert!(w.active_pane(cx).is_activity(), "{action}");
                assert_eq!(group.tabs[8], id);
                assert_eq!(group.tabs[7], source);
                assert!(win.try_find("activity-strip").is_none());
                let origin = win.find(("tab", source)).bounds();
                let tab = win.find(("tab", id)).bounds();
                assert!(origin.right() <= tab.left() && origin.top() < tab.bottom());
                assert!(
                    tab.size.width < win.find(("strip", w.group(source))).bounds().size.width / 2.
                );
                tools.push(id);
            })
            .unwrap();
        }
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for tool in tools {
            assert!(win.find(("tab", tool)).visible());
        }
    })
    .unwrap();
}

#[gpui_kit::test]
async fn search_tabs_keep_independent_queries_and_return_to_the_source(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    for name in ["first.txt", "second.txt", "only.log"] {
        std::fs::write(dir.path().join(name), b"item").unwrap();
    }
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1200.), px(820.)));
    cx.run_until_parked();
    let source = cx.update(|cx| {
        workspace.update(cx, |w, _| {
            w.settings.show_tabs = false;
            w.settings.tab_bar.hide_single = true;
            w.settings.tab_bar.bottom = true;
            w.settings.legacy_pane_keys = true;
            w.active
        })
    });
    let step = |cx: &mut TestAppContext, action: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx));
            assert!(win.try_find("activity-strip").is_none());
            let w = workspace.read(cx);
            match action {
                "first" | "only" => {
                    assert!(w.active_pane(cx).is_search());
                    assert!(win.find(("tab", source)).visible());
                    assert!(win.find(("tab", w.active)).visible());
                    assert_eq!(win.find("search_mask").focused(), Some(true));
                    let name = win.find("search-name-group").bounds();
                    let location = win.find("search-location-group").bounds();
                    let content = win.find("search-content-group").bounds();
                    assert!(name.size.width > px(0.));
                    assert!(name.right() <= location.left() || name.bottom() <= location.top());
                    assert!(
                        location.right() <= content.left() || location.bottom() <= content.top()
                    );
                    win.input(action, cx);
                    win.press("enter", cx);
                }
                "check-first" | "check-only" => {
                    assert!(w.active_pane(cx).is_search());
                    let mask = action.strip_prefix("check-").unwrap();
                    assert_eq!(win.find("search_mask").value(), Some(mask));
                    assert!(win.find(("search-result", 0usize)).visible());
                    assert!(win.try_find(("search-result", 1usize)).is_none());
                }
                "source" => {
                    assert_eq!(w.active, source);
                    assert!(win.try_find("search_mask").is_none());
                }
                "hit" => win.click(("search-result", 0usize), cx),
                "first-tab" => win.click(("job-item", 1usize), cx),
                "job-hide" | "job-list" => win.click(action, cx),
                _ => win.press(action, cx),
            }
        })
        .unwrap();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(330));
        cx.run_until_parked();
    };
    for action in [
        "ctrl-f",
        "first",
        "check-first",
        "ctrl-tab",
        "source",
        "ctrl-tab",
        "check-first",
        "alt-f7",
        "only",
        "check-only",
        "job-list",
        "first-tab",
        "check-first",
        "ctrl-shift-tab",
        "check-only",
        "hit",
        "source",
        "ctrl-tab",
        "check-only",
        "ctrl-w",
    ] {
        step(cx, action);
    }
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.files.len(), 2);
        assert_eq!(
            w.files[&source].pane.read(cx).current().unwrap().path,
            dir.path().join("only.log")
        );
    });
}

#[gpui_kit::test]
async fn remote_search_retains_results_but_releases_the_disconnected_provider(
    cx: &mut TestAppContext,
) {
    use itinavis_files::{Entry, FileSource, Kind};
    use std::{io, path::Path};
    struct Remote;
    impl FileSource for Remote {
        fn is_remote(&self) -> bool {
            true
        }
        fn is_link(&self, _: &Path) -> io::Result<bool> {
            Ok(false)
        }
        fn list(&self, root: &Path) -> io::Result<Vec<Entry>> {
            Ok(vec![Entry::posix(
                root.join("only.log"),
                Kind::File,
                Some(4),
            )])
        }
        fn open(&self, _: &Path) -> io::Result<Box<dyn io::Read + Send>> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let remote = Location {
        source: Arc::new(Remote),
        path: "/root".into(),
    };
    let provider = Arc::downgrade(&remote.source);
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| {
                    let mut w = Workspace::open_workspace(folder, true, win, cx);
                    w.add_files(0, remote, win, cx);
                    w
                })
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1200.), px(820.)));
    cx.run_until_parked();
    for action in [
        "ctrl-f",
        "run",
        "disconnect",
        "offline",
        "close-source",
        "released",
        "ctrl-w",
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx));
            match action {
                "run" => {
                    win.input("only", cx);
                    win.press("enter", cx);
                }
                "disconnect" => {
                    assert!(win.find(("search-result", 0usize)).visible());
                    let pane = workspace.read(cx).files[&0].pane.clone();
                    pane.update(cx, itinavis_files_ui::FilePane::disconnect_searches);
                }
                "offline" => {
                    assert_eq!(win.find("search-go").disabled(), Some(true));
                    win.click(("search-result", 0usize), cx);
                }
                "close-source" => workspace.update(cx, |w, cx| {
                    assert!(w.active_pane(cx).is_search());
                    w.close_tab(0, win, cx);
                }),
                "released" => {
                    assert!(provider.upgrade().is_none());
                    assert!(win.find(("search-result", 0usize)).visible());
                    assert_eq!(win.find("job-hide").disabled(), Some(true));
                    assert_eq!(win.find("search-go").disabled(), Some(true));
                }
                _ => win.press(action, cx),
            }
        })
        .unwrap();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(330));
        cx.run_until_parked();
    }
    cx.update(|cx| assert!(workspace.read(cx).files.is_empty()));
}

#[gpui_kit::test]
async fn folder_preview_opens_a_regular_report_tab_and_keeps_the_source(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("projects");
    let nested = target.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(nested.join("example.txt"), b"abcd").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    cx.run_until_parked();
    let source = cx.update(|cx| workspace.read(cx).active);
    let step = |cx: &mut TestAppContext, action: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match action {
                "folder-details" | "space-root" => win.click(action, cx),
                "root" => {
                    let w = workspace.read(cx);
                    assert_ne!(w.active, source);
                    assert_eq!(w.group(source), w.group(w.active));
                    assert!(w.active_pane(cx).is_analysis());
                    assert_eq!(w.active_pane(cx).folder().path, target);
                    assert!(win.find(("tab", w.active)).visible());
                    assert_report_layout(win);
                    assert!(win.find("space-inspector").visible());
                    assert!(win.try_find("activity-strip").is_none());
                }
                "source" => {
                    let w = workspace.read(cx);
                    assert_eq!(w.active, source);
                    assert_eq!(w.active_pane(cx).folder().path, dir.path());
                    assert_eq!(w.active_pane(cx).current().unwrap().size, Some(4));
                }
                "nested" => win.double_click(("space-row", 0usize), cx),
                _ => win.press(action, cx),
            }
        })
        .unwrap();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(330));
        cx.run_until_parked();
    };
    for action in [
        "home",
        "down",
        "ctrl-q",
        "folder-details",
        "root",
        "nested",
        "space-root",
        "ctrl-tab",
        "source",
        "ctrl-tab",
        "root",
        "ctrl-w",
        "source",
    ] {
        step(cx, action);
        if action == "space-root" {
            // Return to the same report below the wide desktop layout threshold.
            cx.simulate_window_resize(window, size(px(840.), px(680.)));
            cx.run_until_parked();
        }
    }
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.files.len(), 1);
        assert!(!w.activities.has(itinavis_files_ui::ActivityKind::Space));
    });
}

#[gpui_kit::test]
async fn mac_file_commands_and_background_tabs_share_the_original_folder(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("first.txt"), "file").unwrap();
    std::fs::write(path.join("second.log"), "log").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: path.clone(),
    };
    cx.set_platform_info(PlatformInfo {
        os: OperatingSystem::Mac,
        target: PlatformTarget::Native,
    });
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1100.), px(750.)));
    cx.run_until_parked();
    let source = cx.update(|cx| workspace.read(cx).active);
    let step = |cx: &mut TestAppContext, action: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx), "{action} opened a dialog");
            match action {
                "form" => {
                    let w = workspace.read(cx);
                    assert_ne!(w.active, source);
                    assert_eq!(w.group(source), w.group(w.active));
                    assert!(w.active_pane(cx).is_search());
                    assert!(win.find(("tab", w.active)).visible());
                    assert!(win.find(("tab", source)).visible());
                    assert!(win.try_find("activity-strip").is_none());
                    assert!(win.find("search.general").visible());
                    assert!(win.find("search_mask").visible());
                }
                "query" => {
                    win.input("*.txt", cx);
                    win.press("enter", cx);
                }
                "results" => {
                    assert_eq!(win.find("search_mask").value(), Some("*.txt"));
                    assert!(win.find(("search-result", 0usize)).visible());
                    assert!(win.try_find(("search-result", 1usize)).is_none());
                }
                "files" => {
                    assert!(win.try_find("activity-strip").is_none());
                    assert!(win.try_find("search_mask").is_none());
                    assert_eq!(workspace.read(cx).active, source);
                    assert_eq!(workspace.read(cx).active_pane(cx).folder().path, path);
                }
                "search-tab" | "map-tab" => {
                    let w = workspace.read(cx);
                    let (&id, _) = w
                        .files
                        .iter()
                        .find(|(_, slot)| {
                            let pane = slot.pane.read(cx);
                            if action == "search-tab" {
                                pane.is_search()
                            } else {
                                pane.is_analysis()
                            }
                        })
                        .unwrap();
                    win.click(("tab", id), cx);
                }
                "analysis" => assert_report_layout(win),
                "closed" => {
                    let w = workspace.read(cx);
                    assert_eq!(w.files.len(), 1);
                    assert_eq!(w.active, source);
                    assert!(!w.activities.has(itinavis_files_ui::ActivityKind::Search));
                }
                "job-close" | "job-hide" | "activity.current" => win.click(action, cx),
                "expanded" | "restored" => {
                    assert!(win.try_find("job-expand").is_none());
                    assert_eq!(
                        workspace.read(cx).active_pane(cx).activity_expanded(cx),
                        action == "expanded"
                    );
                }
                _ => win.press(action, cx),
            }
        })
        .unwrap();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(330));
        cx.run_until_parked();
    };
    step(cx, "cmd-a");
    cx.update(|cx| assert_eq!(workspace.read(cx).active_pane(cx).selected_items().len(), 2));
    step(cx, "cmd-up");
    cx.update(|cx| assert_eq!(workspace.read(cx).active_pane(cx).folder().path, dir.path()));
    for action in [
        "cmd-[",
        "cmd-f",
        "form",
        "query",
        "results",
        "cmd-shift-enter",
        "expanded",
        "cmd-shift-enter",
        "restored",
        "results",
        "escape",
        "files",
        "cmd-shift-s",
        "activity.current",
        "analysis",
        "cmd-shift-enter",
        "expanded",
        "analysis",
        "cmd-shift-enter",
        "restored",
        "analysis",
        "job-hide",
        "files",
        "search-tab",
        "results",
        "map-tab",
        "analysis",
        "job-close",
        "search-tab",
        "cmd-w",
        "closed",
    ] {
        step(cx, action);
    }
}
