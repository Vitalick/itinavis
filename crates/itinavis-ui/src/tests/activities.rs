use super::{Workspace, bind_keys};
use gpui_kit::{
    AppContext, OperatingSystem, PlatformInfo, PlatformTarget, TestAppContext,
    component::WindowExt, px, size, test::TestWindowExt,
};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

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
                "analysis" => assert!(win.find("space-map").visible()),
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
