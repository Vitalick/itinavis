use super::{ActivityKind, Status};
use crate::{FilePane, PaneOptions};
use gpui_kit::{AppContext, TestAppContext, component::WindowExt, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::{fs, sync::Arc, time::Duration};

#[gpui_kit::test]
async fn hidden_searches_keep_independent_results_and_close_individually(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    for name in ["first.txt", "second.txt", "only.log"] {
        fs::write(temp.path().join(name), b"item").unwrap();
    }
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1120.), px(840.)));
    cx.run_until_parked();
    let jobs = cx.update(|cx| pane.read(cx).activities.clone());
    let action = |cx: &mut TestAppContext, action: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx), "{action} opened a dialog");
            match action {
                "new" => pane.update(cx, |p, cx| p.search_files(win, cx)),
                "expand" => {
                    assert!(win.try_find("job-expand").is_none());
                    win.press("ctrl-shift-enter", cx);
                }
                "*.txt" | "*.log" => {
                    win.input(action, cx);
                    win.press("enter", cx);
                }
                "resume" => {
                    assert!(!win.has_active_dialog(cx));
                    let job = jobs.jobs.borrow()[0].clone();
                    job.show(&jobs, win, cx);
                }
                "first" => win.click(("job-item", 1usize), cx),
                "second" => {
                    let row = win.find(("job-item", 0usize)).bounds();
                    assert!(row.right() <= win.viewport_size().width);
                    win.click(("job-item", 0usize), cx);
                }
                "check-first" => {
                    assert_eq!(win.find("search_mask").value(), Some("*.txt"));
                    assert!(win.find(("search-result", 1usize)).visible());
                    assert!(win.try_find(("search-result", 2usize)).is_none());
                }
                "check-second" => {
                    assert_eq!(win.find("search_mask").value(), Some("*.log"));
                    assert!(win.find(("search-result", 0usize)).visible());
                    assert!(win.try_find(("search-result", 1usize)).is_none());
                }
                _ => win.click(action, cx),
            }
        })
        .unwrap();
        cx.background_executor
            .advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
    };
    for command in [
        "new", "*.txt", "expand", "job-hide", "new", "*.log", "job-hide",
    ] {
        action(cx, command);
    }
    let first = cx.update(|cx| {
        let jobs = jobs.jobs.borrow();
        assert_eq!(jobs.len(), 2);
        assert!(jobs.iter().all(|job| job.state(cx).0 == Status::Done));
        assert!(jobs[0].expanded(cx) && !jobs[1].expanded(cx));
        jobs[0].id()
    });
    // Resuming an existing search must not walk the directory again.
    fs::write(temp.path().join("later.txt"), b"new").unwrap();
    for command in [
        "resume",
        "check-first",
        "job-list",
        "second",
        "check-second",
        "job-list",
        "first",
        "check-first",
        "job-list",
        "second",
        "job-close",
    ] {
        action(cx, command);
    }
    cx.update(|cx| {
        let jobs = jobs.jobs.borrow();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].id(), first);
        assert!(jobs[0].expanded(cx));
    });
    for command in ["resume", "check-first", "job-close"] {
        action(cx, command);
    }
    assert!(!jobs.has(ActivityKind::Search));
}
