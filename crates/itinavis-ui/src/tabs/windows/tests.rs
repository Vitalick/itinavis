use super::{Arc, LocalFiles, Location, Windows, Workspace};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use itinavis_files_ui::{FileDesign, FileLayout};

#[gpui_kit::test]
async fn moving_to_a_new_window_and_back_preserves_the_pane_and_draft(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            crate::bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    let original = cx.update(|cx| w.read(cx).files[&0].pane.entity_id());
    for action in ["ctrl-f", "draft", "job-hide"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match action {
                "draft" => win.input("*.log", cx),
                "job-hide" => win.click("job-hide", cx),
                _ => win.press(action, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("ctrl-down", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.input("unfinished", cx);
        w.update(cx, |w, cx| {
            w.update_pane(cx, |p, cx| {
                p.set_design(Some(FileDesign::Finder), cx);
                p.set_layout(FileLayout::SmallIcons, cx);
            });
            w.new_window(Some(0), win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let windows = cx.update(|cx| cx.global::<Windows>().0.clone());
    assert_eq!(windows.len(), 2);
    let target = windows[1].owner.upgrade().unwrap();
    cx.update(|cx| {
        use itinavis_files_ui::ActivityKind;
        assert!(!w.read(cx).activities.has(ActivityKind::Search));
        assert!(target.read(cx).activities.has(ActivityKind::Search));
    });
    for action in ["select", "retype", "check"] {
        cx.update_window(windows[1].handle, |_, win, cx| {
            win.render_frame(cx);
            match action {
                "select" => win.click(("activity-tab", 0usize), cx),
                "retype" => {
                    assert_eq!(win.find("search_mask").value(), Some("*.log"));
                    win.press(
                        if cfg!(target_os = "macos") {
                            "cmd-a"
                        } else {
                            "ctrl-a"
                        },
                        cx,
                    );
                    win.input("*.rs", cx);
                }
                _ => {
                    assert_eq!(win.find("search_mask").value(), Some("*.rs"));
                    win.click("job-hide", cx);
                }
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        use gpui_kit::component::ActiveTheme;
        let dark = cx.theme().is_dark();
        w.update(cx, |w, cx| w.perform(crate::menus::Item::Theme, win, cx));
        assert_ne!(dark, cx.theme().is_dark());
        assert!(target.read(cx).settings.appearance == w.read(cx).settings.appearance);
        target.update(cx, |other, cx| {
            let mut next = other.settings.clone();
            next.viewers.remember = !other.settings.viewers.remember;
            other.publish_settings(next, cx);
            other.save_settings(cx);
        });
        assert_eq!(
            target.read(cx).settings.viewers.remember,
            w.read(cx).settings.viewers.remember
        );
        assert!(crate::settings::Settings::read().appearance == w.read(cx).settings.appearance);
    })
    .unwrap();
    cx.update_window(windows[1].handle, |_, win, cx| {
        win.render_frame(cx);
        target.update(cx, |w, cx| {
            assert_eq!(w.files.len(), 1);
            assert_eq!(w.files[&w.active].pane.entity_id(), original);
            assert_eq!(w.active_pane(cx).design(), FileDesign::Finder);
            assert_eq!(w.active_pane(cx).layout(), FileLayout::SmallIcons);
            assert_eq!(
                win.find(("local-command", w.active)).value(),
                Some("unfinished")
            );
            w.transfer_to_window(w.active, &windows[0], None, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let current = w.read(cx);
        assert_eq!(current.files.len(), 1);
        assert_eq!(current.files[&current.active].pane.entity_id(), original);
        assert_eq!(current.active_pane(cx).design(), FileDesign::Finder);
        assert_eq!(current.active_pane(cx).layout(), FileLayout::SmallIcons);
        assert_eq!(
            win.find(("local-command", current.active)).value(),
            Some("unfinished")
        );
        win.press("alt-1", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(w.read(cx).files.len(), 1);
        assert_eq!(
            w.read(cx).files[&w.read(cx).active].pane.entity_id(),
            original
        );
        assert!(target.read(cx).files.is_empty());
        assert!(
            w.read(cx)
                .activities
                .has(itinavis_files_ui::ActivityKind::Search)
        );
        assert!(
            !target
                .read(cx)
                .activities
                .has(itinavis_files_ui::ActivityKind::Search)
        );
    });
}
