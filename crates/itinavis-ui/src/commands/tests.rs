use crate::{Settings, Workspace, bind_keys, tests::SELECT_ALL_TEXT};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

#[gpui_kit::test]
async fn local_command_focus_history_and_drafts_follow_their_tab_and_folder(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let child = dir.path().join("child");
    std::fs::create_dir(&child).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let mut settings = Settings::read();
    settings.startup.dual = true;
    settings.configured = true;
    settings.save().unwrap();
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
    // The test platform dispatches focus events only for its active window.
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    let keys = |cx: &mut TestAppContext, keys: &[&str]| {
        for &key in keys {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                if let Some(text) = key.strip_prefix('=') {
                    win.input(text, cx);
                } else {
                    win.press(key, cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
        }
    };
    let lines = |cx: &mut TestAppContext, id: usize, expected: &str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let right = win.find(workspace.read(cx).command_input_id(id));
            assert!(win.try_find(("local-command", 0usize)).is_none());
            assert!(right.visible());
            assert_eq!(
                workspace.read(cx).files[&0]
                    .command
                    .as_ref()
                    .unwrap()
                    .input
                    .read(cx)
                    .value()
                    .as_str(),
                "left draft"
            );
            assert_eq!(right.value(), Some(expected));
            assert_eq!(workspace.read(cx).active, id);
        })
        .unwrap();
    };
    let draft_height = |cx: &mut TestAppContext, expected: &str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let line = workspace.read(cx).files[&0].command.as_ref().unwrap();
            assert_eq!(line.input.read(cx).value(), expected);
            win.find("command-footer").bounds().size.height
        })
        .unwrap()
    };
    keys(cx, &["ctrl-down", "=first"]);
    let single = draft_height(cx, "first");
    keys(cx, &["shift-enter", "=second"]);
    assert!(draft_height(cx, "first\nsecond") > single);
    cx.update_window(window, |_, win, cx| win.click("command-newline", cx))
        .unwrap();
    cx.run_until_parked();
    keys(cx, &["=third"]);
    draft_height(cx, "first\nsecond\nthird");
    keys(cx, &[SELECT_ALL_TEXT, "backspace", "=left draft"]);
    keys(cx, &["escape", "tab"]);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("local-command", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    keys(cx, &["=cd .", "enter", "ctrl-down", "=cd .."]);
    lines(cx, 1, "cd ..");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("command-history", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("command-recall", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    lines(cx, 1, "cd .");
    keys(cx, &["down"]);
    lines(cx, 1, "cd ..");
    keys(cx, &["up"]);
    lines(cx, 1, "cd .");
    let change_folder = |cx: &mut TestAppContext, target: &std::path::Path| {
        cx.update(|cx| {
            workspace.update(cx, |w, cx| {
                w.update_pane(cx, |p, cx| p.go_to(target.into(), cx));
            })
        });
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(workspace.read(cx).active_pane(cx).folder().path, target));
    };
    change_folder(cx, &child);
    lines(cx, 1, "");
    keys(cx, &["enter"]);
    cx.update(|cx| assert_eq!(workspace.read(cx).active_pane(cx).folder().path, child));
    keys(cx, &["=child draft"]);
    change_folder(cx, dir.path());
    lines(cx, 1, "cd ..");
    change_folder(cx, &child);
    lines(cx, 1, "child draft");
    keys(cx, &["escape", "ctrl-t", "ctrl-down", "up"]);
    let other = cx.update(|cx| workspace.read(cx).active);
    assert_ne!(other, 1);
    lines(cx, other, "");
    keys(cx, &["=second tab", "escape", "ctrl-tab"]);
    lines(cx, 1, "child draft");
    keys(cx, &["ctrl-tab"]);
    lines(cx, other, "second tab");

    // The shared field follows the pane switched to by the keyboard.
    keys(cx, &["escape", "tab", "ctrl-down"]);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find(workspace.read(cx).command_input_id(0usize))
                .focused(),
            Some(true)
        );
        assert_eq!(
            win.find(workspace.read(cx).command_input_id(0usize))
                .value(),
            Some("left draft")
        );
        assert!(win.try_find(("local-command", other)).is_none());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(workspace.read(cx).active, 0));
}

#[test]
fn local_command_executes_every_line() {
    let dir = tempfile::tempdir().unwrap();
    let result = super::execute("echo first\necho second", dir.path()).unwrap();
    assert_eq!(result.lines().collect::<Vec<_>>(), ["first", "second"]);
}
