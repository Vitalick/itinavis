use super::*;
use gpui_kit::{App, ClipboardItem, OperatingSystem, PlatformInfo, Window, component::WindowExt};

#[gpui_kit::test]
async fn windows_paste_and_context_menu(cx: &mut TestAppContext) {
    check(cx, OperatingSystem::Windows).await;
}

#[gpui_kit::test]
async fn linux_paste_and_insert(cx: &mut TestAppContext) {
    check(cx, OperatingSystem::Linux).await;
}

#[gpui_kit::test]
async fn mac_command_paste(cx: &mut TestAppContext) {
    check(cx, OperatingSystem::Mac).await;
}

async fn check(cx: &mut TestAppContext, os: OperatingSystem) {
    cx.set_platform_info(PlatformInfo { os, ..MAC });
    let dir = tempfile::tempdir().unwrap();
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
    let (input, received) = async_channel::bounded(8);
    let (_live, output) = async_channel::bounded(1);
    let shell = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            workspace.update(cx, |w, cx| {
                let owner = cx.weak_entity();
                assert!(
                    w.tab_hint_text(w.active, cx)
                        .starts_with(&itinavis::label("tabs.local_files"))
                );
                let shell =
                    cx.new(|cx| Shell::new(Loopback { input, output }, "test".into(), owner, cx));
                let slot = w.files.get_mut(&w.active).unwrap();
                slot.terminal_tab = true;
                slot.shell = Some(shell.clone());
                assert!(
                    w.tab_hint_text(w.active, cx)
                        .starts_with(&itinavis::label("tabs.local_terminal"))
                );
                win.focus(&shell.read(cx).focus.clone(), cx);
                cx.notify();
                shell
            })
        })
        .unwrap();
    cx.simulate_window_resize(window, size(px(800.), px(480.)));
    cx.run_until_parked();
    let step = |cx: &mut TestAppContext, action: &dyn Fn(&mut Window, &mut App)| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let paste = |cx: &mut TestAppContext, shortcut: &str, text: &str| {
        step(cx, &|win, cx| {
            assert!(shell.read(cx).focus.is_focused(win), "before {shortcut}");
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
            if shortcut == "menu" {
                win.right_click("terminal-screen", cx);
            } else {
                win.press(shortcut, cx);
            }
        });
        if shortcut == "menu" {
            step(cx, &|win, cx| {
                let badge = if cfg!(target_os = "macos") {
                    "shortcut-Ctrl+V"
                } else {
                    "shortcut-Ctrl+Shift+V"
                };
                win.within("popup-menu").click(badge, cx);
            });
        }
    };
    let check_dialog = |cx: &mut TestAppContext| {
        step(cx, &|win, cx| {
            assert!(received.is_empty());
            assert!(win.has_active_dialog(cx));
            assert!(win.find("paste-editor").visible());
            assert!(win.find("ok").visible());
            assert_eq!(win.find("ok").focused(), Some(true));
        });
    };
    let closed = |cx: &mut TestAppContext| {
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        step(cx, &|win, cx| {
            assert!(!win.has_active_dialog(cx));
            assert!(shell.read(cx).focus.is_focused(win), "restore focus to PTY");
            assert!(received.is_empty(), "never deliver twice");
        });
    };
    let chord = if os == OperatingSystem::Mac {
        "cmd-v"
    } else {
        "ctrl-shift-v"
    };
    paste(cx, "ctrl-v", "not a shell command");
    assert_eq!(received.try_recv().unwrap(), b"\x16");
    paste(cx, chord, "  plain\ttext  ");
    assert_eq!(received.try_recv().unwrap(), b"  plain\ttext  ");
    closed(cx);
    paste(cx, chord, "first\r\nsecond\n");
    check_dialog(cx);
    step(cx, &|win, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("new value".into()));
        win.press("enter", cx);
    });
    assert_eq!(received.try_recv().unwrap(), b"first\rsecond\r");
    closed(cx);
    if os == OperatingSystem::Mac {
        return;
    }
    paste(cx, "shift-insert", "one");
    assert_eq!(received.try_recv().unwrap(), b"one");
    paste(cx, "shift-insert", "command\r");
    check_dialog(cx);
    step(cx, &|win, cx| win.press("escape", cx));
    closed(cx);
    if os != OperatingSystem::Windows {
        return;
    }
    paste(cx, "menu", "from menu");
    assert_eq!(received.try_recv().unwrap(), b"from menu");
    closed(cx);
    step(cx, &|_, cx| {
        shell.update(cx, |s, _| s.parser.process(b"\x1b[?2004h"))
    });
    paste(cx, "menu", "replace\nme");
    check_dialog(cx);
    step(cx, &|win, cx| win.click("paste-editor", cx));
    step(cx, &|win, cx| win.press(crate::tests::SELECT_ALL_TEXT, cx));
    step(cx, &|win, cx| win.input("edited", cx));
    step(cx, &|win, cx| win.press("enter", cx));
    step(cx, &|win, cx| {
        assert!(win.has_active_dialog(cx));
        assert!(
            received.is_empty(),
            "Enter in the editor should insert a newline"
        );
        win.input("текст", cx);
    });
    step(cx, &|win, cx| win.click("ok", cx));
    assert_eq!(
        received.try_recv().unwrap(),
        "\x1b[200~edited\nтекст\x1b[201~".as_bytes()
    );
    closed(cx);
    paste(cx, "menu", "do not\nsend");
    check_dialog(cx);
    step(cx, &|win, cx| win.click("cancel", cx));
    closed(cx);
    paste(cx, chord, "must not\nfollow a moved terminal");
    check_dialog(cx);
    step(cx, &|win, cx| {
        shell.update(cx, |s, _| s.epoch += 1);
        win.press("enter", cx);
    });
    closed(cx);
}
