use super::*;
use gpui_kit::{AnyWindowHandle, Entity, OperatingSystem, PlatformInfo, PlatformTarget};

async fn files(
    cx: &mut TestAppContext,
    os: OperatingSystem,
    folder: Location,
) -> (AnyWindowHandle, Entity<Workspace>) {
    cx.set_platform_info(PlatformInfo {
        os,
        target: PlatformTarget::Native,
    });
    let result = cx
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
    cx.run_until_parked();
    result
}

#[gpui_kit::test]
async fn letter_navigation_uses_typed_text_wraps_and_keeps_marks(cx: &mut TestAppContext) {
    use gpui_kit::{KeyDownEvent, Keystroke, PlatformInput};
    let dir = tempfile::tempdir().unwrap();
    for file in ["Alpha", "apple", "Beta", "Яблоко", "ящик"] {
        std::fs::write(dir.path().join(file), "").unwrap();
    }
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, workspace) = files(cx, OperatingSystem::Windows, folder).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let current = |cx: &gpui_kit::App| {
            workspace
                .read(cx)
                .active_pane(cx)
                .current()
                .unwrap()
                .path
                .clone()
        };
        win.press("b", cx);
        assert!(current(cx).ends_with("Beta"));
        win.press("insert", cx);
        win.press("a", cx);
        assert!(current(cx).ends_with("Alpha"));
        win.press("a", cx);
        assert!(current(cx).ends_with("apple"));
        win.press("a", cx);
        win.press("z", cx);
        assert!(current(cx).ends_with("Alpha"));
        for (text, name) in [("я", "Яблоко"), ("Я", "ящик"), ("я", "Яблоко")] {
            let mut keystroke = Keystroke::parse("z").unwrap();
            keystroke.key_char = Some(text.into());
            win.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke,
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
            assert!(current(cx).ends_with(name));
        }
        let marked = workspace.read(cx).active_pane(cx).selected_items();
        assert_eq!(marked.len(), 1);
        assert!(marked[0].path.ends_with("Beta"));
    })
    .unwrap();
}

async fn toggle_hidden(cx: &mut TestAppContext, os: OperatingSystem, keys: [&'static str; 2]) {
    let dir = tempfile::tempdir().unwrap();
    let hidden = [dir.path().join(".private"), dir.path().join(".notes")];
    std::fs::create_dir(&hidden[0]).unwrap();
    std::fs::write(&hidden[1], "hidden").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, workspace) = files(cx, os, folder).await;
    let original = cx.update(|cx| workspace.read(cx).settings.options.show_hidden);
    for (key, expected) in [(keys[0], !original), (keys[1], original)] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let w = workspace.read(cx);
            assert_eq!(w.tab_options(w.active).show_hidden, expected, "{key}");
            assert_eq!(w.settings.options.show_hidden, original);
            #[cfg(unix)]
            for path in &hidden {
                let id = Arc::<std::path::Path>::from(path.as_path());
                assert_eq!(win.try_find(id).is_some(), expected, "{key} {path:?}");
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn mac_toggles_hidden_files_in_the_active_tab(cx: &mut TestAppContext) {
    toggle_hidden(cx, OperatingSystem::Mac, ["cmd-shift-.", "cmd->"]).await;
}

#[gpui_kit::test]
async fn windows_toggles_hidden_files_in_the_active_tab(cx: &mut TestAppContext) {
    toggle_hidden(cx, OperatingSystem::Windows, ["ctrl-shift-.", "ctrl->"]).await;
}

#[gpui_kit::test]
async fn mac_control_q_previews_and_command_q_closes_all_windows(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.txt"), "file").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, workspace) = files(cx, OperatingSystem::Mac, folder.clone()).await;
    let press = |key, cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    press("down", cx);
    press("ctrl-q", cx);
    cx.update(|cx| assert!(workspace.read(cx).preview.is_some()));
    press("cmd-y", cx);
    cx.update(|cx| assert!(workspace.read(cx).preview.is_none()));
    press("cmd-shift-r", cx);
    cx.update(|cx| assert!(workspace.read(cx).active_pane(cx).is_activity()));
    let _other = cx
        .update(|cx| Workspace::workspace_window(folder, cx))
        .await
        .unwrap();
    cx.update(|cx| assert_eq!(cx.windows().len(), 2));
    press("cmd-q", cx);
    cx.update(|cx| assert!(cx.windows().is_empty()));
}
