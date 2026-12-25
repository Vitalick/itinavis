use super::*;

#[gpui_kit::test]
async fn tab_recipients_change_without_switching_or_recording_direct_input(
    cx: &mut TestAppContext,
) {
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
    let (_keep_open, output) = async_channel::bounded(1);
    let mut receivers = Vec::new();
    cx.simulate_window_resize(window, size(px(1200.), px(720.)));
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        workspace.update(cx, |w, cx| {
            w.settings.command = true;
            w.settings.show_tabs = true;
            w.settings.tab_bar.hide_single = false;
            w.create_tab(0, None, win, cx);
            w.create_tab(w.active, None, win, cx);
            for id in 0..3 {
                let (input, received) = async_channel::bounded(32);
                receivers.push(received);
                let session = Loopback {
                    input,
                    output: output.clone(),
                };
                let owner = cx.weak_entity();
                let shell = cx.new(|cx| Shell::new(session, format!("build-{id}"), owner, cx));
                let slot = w.files.get_mut(&id).unwrap();
                slot.shell = Some(shell);
                slot.terminal_tab = true;
            }
            w.select_tab(0, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let act = |cx: &mut TestAppContext,
               action: &dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    act(cx, &|win, cx| {
        for id in ["command-targets", "direct", "command-series"] {
            assert!(win.find(id).visible());
        }
        win.click("command-targets", cx);
    });
    act(cx, &|win, cx| {
        assert!(win.find("selected-recipients").visible());
        win.click("command-targets", cx);
    });
    act(cx, &|win, cx| {
        assert!(win.try_find("selected-recipients").is_none());
        win.click("command-series", cx);
        win.click(("tab-recipient", 1usize), cx);
    });
    act(cx, &|win, cx| {
        assert_eq!(workspace.read(cx).active, 0);
        win.click("direct", cx);
    });
    act(cx, &|win, cx| {
        assert!(win.find("command-caret").visible());
        win.press("x", cx);
    });
    assert_eq!(receivers[0].try_recv().unwrap(), b"x");
    assert_eq!(receivers[1].try_recv().unwrap(), b"x");
    assert!(receivers[2].is_empty());
    for id in [1usize, 2] {
        act(cx, &|win, cx| win.click(("tab-recipient", id), cx));
    }
    act(cx, &|win, cx| {
        assert_eq!(workspace.read(cx).active, 0);
        assert!(win.find("command-caret").visible());
        assert!(win.try_find(("clear-tab-selection", 0usize)).is_none());
        for key in ["h", "o", "s", "t", "n", "a", "m", "e"] {
            win.press(key, cx);
        }
    });
    for id in [0, 2] {
        let data: Vec<u8> = std::iter::from_fn(|| receivers[id].try_recv().ok())
            .flatten()
            .collect();
        assert_eq!(data, b"hostname");
    }
    assert!(receivers[1].is_empty());
    act(cx, &|win, cx| {
        assert!(win.try_find("command-live-text").is_none());
        win.right_click("command-live", cx);
    });
    act(cx, &|win, cx| {
        for id in ["selected-recipients", "picker-direct", "picker-delivery"] {
            assert!(win.find(id).visible());
        }
        win.click(("destination", 1usize), cx);
        win.click(("destination", 2usize), cx);
        win.click("command-live", cx);
    });
    act(cx, &|win, cx| {
        win.press("y", cx);
        win.press("escape", cx);
    });
    assert_eq!(receivers[0].try_recv().unwrap(), b"y");
    assert_eq!(receivers[1].try_recv().unwrap(), b"y");
    assert!(receivers[2].is_empty());
    act(cx, &|win, cx| {
        assert!(win.find("terminal-command").visible());
        let draft = workspace
            .read(cx)
            .shell()
            .unwrap()
            .read(cx)
            .draft
            .as_ref()
            .unwrap();
        assert!(draft.read(cx).value().is_empty());
        win.click("command-series", cx);
        win.click("terminal-command", cx);
        win.input("pwd", cx);
        win.press("enter", cx);
    });
    assert_eq!(receivers[0].try_recv().unwrap(), b"pwd\r");
    assert_eq!(receivers[1].try_recv().unwrap(), b"pwd\r");
    assert!(receivers[2].is_empty());
    for width in [560., 336.] {
        cx.simulate_window_resize(window, size(px(width), px(560.)));
        act(cx, &|win, _| {
            let footer = win.find("command-footer").bounds();
            for id in [
                "command-audience",
                "direct",
                "command-series",
                "command-input-slot",
                "command-submit",
            ] {
                let b = win.find(id).bounds();
                assert!(
                    b.size.width > px(0.)
                        && b.left() >= footer.left()
                        && b.right() <= footer.right(),
                    "{id}: {b:?} in {footer:?}"
                );
            }
        });
    }
}
