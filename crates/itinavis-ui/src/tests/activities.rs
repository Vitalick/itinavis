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
    let step = |cx: &mut TestAppContext, action: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx), "{action} opened a dialog");
            match action {
                "simple" => {
                    assert!(win.find("search_mask").visible());
                    assert!(win.try_find("search_general").is_none());
                }
                "advanced" => assert!(win.find("search_general").visible()),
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
                    assert!(win.find("activity-strip").visible());
                    assert!(win.try_find("search_mask").is_none());
                    assert_eq!(workspace.read(cx).active_pane(cx).folder().path, path);
                }
                "search-tab" => win.click(("activity-tab", 0usize), cx),
                "map-tab" => win.click(("activity-tab", 1usize), cx),
                "analysis" => assert_report_layout(win),
                "closed" => assert!(win.try_find("activity-strip").is_none()),
                "job-close" | "search-mode" | "job-hide" | "job-expand" | "job_current" => {
                    win.click(action, cx)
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
        "simple",
        "search-mode",
        "advanced",
        "search-mode",
        "query",
        "results",
        "escape",
        "files",
        "cmd-shift-s",
        "job_current",
        "analysis",
        "job-expand",
        "analysis",
        "job-hide",
        "files",
        "search-tab",
        "results",
        "map-tab",
        "analysis",
        "job-close",
        "files",
        "search-tab",
        "cmd-w",
        "closed",
    ] {
        step(cx, action);
    }
}
