use super::*;

use gpui_kit::{AnyWindowHandle, App, Entity, Modifiers, Window, component::WindowExt};

struct Terminals {
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
    receivers: Vec<Receiver<Vec<u8>>>,
    _keep_open: Sender<Vec<u8>>,
    _dir: tempfile::TempDir,
}

impl Terminals {
    async fn open(cx: &mut TestAppContext) -> Self {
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
        Self {
            window,
            workspace,
            receivers,
            _keep_open,
            _dir: dir,
        }
    }

    fn act(&self, cx: &mut TestAppContext, action: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn assert_live(&self, cx: &mut TestAppContext, expected: &[usize]) {
        self.act(cx, |win, _| {
            for id in 0..3 {
                assert_eq!(
                    win.try_find(("tab-receiving", id)).is_some(),
                    expected.contains(&id),
                    "tab {id}"
                );
            }
        });
    }

    fn assert_draft_targets(&self, cx: &mut TestAppContext, expected: &[usize]) {
        self.act(cx, |win, _| {
            for id in 0..3 {
                assert_eq!(
                    win.try_find(("tab-command-target", id)).is_some(),
                    expected.contains(&id),
                    "draft recipient on tab {id}"
                );
            }
        });
    }
}

#[gpui_kit::test]
async fn renaming_a_recipient_updates_the_command_bar(cx: &mut TestAppContext) {
    let tabs = Terminals::open(cx).await;
    tabs.act(cx, |win, cx| win.double_click(("tab", 0usize), cx));
    tabs.act(cx, |win, cx| {
        win.click("tab-name", cx);
        win.press(
            if cx.platform_info().is_mac() {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        win.input("Example", cx);
        win.click("ok", cx);
    });
    tabs.assert_draft_targets(cx, &[0]);
    tabs.act(cx, |win, _| {
        assert!(
            win.find("command-targets")
                .label()
                .unwrap()
                .ends_with("\nExample")
        );
    });
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn saved_command_runs_on_the_footer_targets_only_after_confirmation(cx: &mut TestAppContext) {
    let path = crate::settings::config_file("terminal-commands.json").unwrap();
    crate::settings::write_json(
        &path,
        &serde_json::json!({"Host":"hostname","Who":"echo {{value}}"}),
    )
    .unwrap();
    crate::settings::write_json(&path.with_extension("pinned.json"), &["Host", "Who"]).unwrap();
    let tabs = Terminals::open(cx).await;
    cx.simulate_window_resize(tabs.window, size(px(1600.), px(840.)));
    let rx = &tabs.receivers;
    let empty = || assert!(rx.iter().all(Receiver::is_empty));
    tabs.act(cx, |win, cx| {
        tabs.workspace.update(cx, |w, cx| {
            w.settings.confirm_saved_broadcast = true;
            w.server_view.commands_pinned = true;
            w.toggle_library(win, cx);
        });
    });
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("unsent", cx);
        win.click("saved-command-Host", cx);
    });
    empty();
    tabs.assert_draft_targets(cx, &[0]);
    tabs.act(cx, |win, cx| win.double_click("saved-command-Host", cx));
    assert_eq!(rx[0].try_recv().unwrap(), b"hostname\r");
    empty();
    tabs.act(cx, |win, cx| win.click(("tab-recipient", 2usize), cx));
    tabs.assert_draft_targets(cx, &[0, 2]);
    tabs.act(cx, |win, cx| win.double_click("saved-command-Who", cx));
    tabs.act(cx, |win, cx| {
        win.input("first", cx);
        win.press("enter", cx);
    });
    tabs.act(cx, |win, cx| {
        assert!(win.find("dont-ask-again").visible());
        win.click("cancel", cx);
    });
    empty();
    tabs.act(cx, |win, cx| win.double_click("saved-command-Host", cx));
    tabs.act(cx, |win, cx| {
        assert!(win.has_active_dialog(cx));
        win.click("dont-ask-again", cx);
        win.click("cancel", cx);
    });
    empty();
    tabs.act(cx, |win, cx| {
        assert!(tabs.workspace.read(cx).settings.confirm_saved_broadcast);
        win.click("command-series", cx);
        win.click("pinned-command-Host", cx);
    });
    empty();
    tabs.act(cx, |win, cx| {
        assert!(win.has_active_dialog(cx));
        win.click("dont-ask-again", cx);
        win.click("ok", cx);
    });
    assert_eq!(rx[0].try_recv().unwrap(), b"hostname\r");
    empty();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(151));
    cx.run_until_parked();
    assert_eq!(rx[2].try_recv().unwrap(), b"hostname\r");
    tabs.act(cx, |win, cx| {
        assert!(!Settings::read().confirm_saved_broadcast);
        win.click("command-series", cx);
        win.click("pinned-command-Who", cx);
    });
    empty();
    tabs.act(cx, |win, cx| {
        assert!(win.has_active_dialog(cx));
        assert_eq!(
            win.find("snippet.value").label(),
            Some(itinavis::label("snippet.param").as_str())
        );
        win.click("snippet.value", cx);
        win.input("test", cx);
    });
    empty();
    tabs.act(cx, |win, cx| win.press("enter", cx));
    for id in [0, 2] {
        assert_eq!(rx[id].try_recv().unwrap(), b"echo test\r");
    }
    empty();
    tabs.act(cx, |win, cx| {
        assert!(!win.has_active_dialog(cx));
        let w = tabs.workspace.read(cx);
        assert_eq!(
            w.shell()
                .unwrap()
                .read(cx)
                .draft
                .as_ref()
                .unwrap()
                .read(cx)
                .value()
                .as_str(),
            "unsent"
        );
    });
}

#[gpui_kit::test]
async fn template_requires_a_fresh_value_and_confirmation_for_two_terminals(
    cx: &mut TestAppContext,
) {
    let path = crate::settings::config_file("terminal-commands.json").unwrap();
    crate::settings::write_json(&path, &serde_json::json!({"Report":"echo"})).unwrap();
    let tabs = Terminals::open(cx).await;
    tabs.act(cx, |win, cx| {
        tabs.workspace.update(cx, |w, cx| {
            w.settings.confirm_saved_broadcast = true;
            w.server_view.commands_pinned = true;
            w.toggle_library(win, cx);
        });
    });
    tabs.act(cx, |win, cx| win.click("saved-command-Report", cx));
    tabs.act(cx, |win, cx| win.click("snippet.edit", cx));
    tabs.act(cx, |win, cx| {
        assert!(win.try_find("snippet.prompt").is_none());
        win.press("end", cx);
        win.input(" ", cx);
        win.click("snippet.insert-param", cx);
        win.render_frame(cx);
        win.input(" ", cx);
        win.click("snippet.insert-param", cx);
        win.render_frame(cx);
        win.click("snippet.prompt", cx);
        win.input("Project", cx);
        win.click("ok", cx);
    });
    tabs.act(cx, |win, cx| {
        assert!(!win.has_active_dialog(cx));
        win.click("saved-command-Report", cx);
        win.render_frame(cx);
        win.click("snippet.edit", cx);
    });
    tabs.act(cx, |win, cx| {
        assert_eq!(win.find("snippet.prompt").value(), Some("Project"));
        win.click("cancel", cx);
    });
    tabs.act(cx, |win, cx| win.click(("tab-recipient", 2usize), cx));
    tabs.assert_draft_targets(cx, &[0, 2]);
    let empty = || assert!(tabs.receivers.iter().all(Receiver::is_empty));
    for value in ["cancel-value", "cancel-run", "final"] {
        tabs.act(cx, |win, cx| win.double_click("saved-command-Report", cx));
        tabs.act(cx, |win, cx| {
            let field = win.find("snippet.value");
            assert_eq!(field.label(), Some("Project {{value}}"));
            assert_eq!(field.value().unwrap_or_default(), "");
            win.input(value, cx);
            win.click(
                if value == "cancel-value" {
                    "cancel"
                } else {
                    "ok"
                },
                cx,
            );
        });
        empty();
        if value != "cancel-value" {
            tabs.act(cx, |win, cx| {
                assert!(win.find("dont-ask-again").visible());
                win.click(
                    if value == "cancel-run" {
                        "cancel"
                    } else {
                        "ok"
                    },
                    cx,
                );
            });
        }
        tabs.act(cx, |win, cx| assert!(!win.has_active_dialog(cx)));
        if value == "final" {
            for id in [0, 2] {
                assert_eq!(
                    tabs.receivers[id].try_recv().unwrap(),
                    b"echo final final\r"
                );
            }
        }
        empty();
    }
}

#[gpui_kit::test]
async fn saved_command_cannot_use_a_reconnected_recipient_after_the_prompt(
    cx: &mut TestAppContext,
) {
    let path = crate::settings::config_file("terminal-commands.json").unwrap();
    crate::settings::write_json(&path, &serde_json::json!({"Test":"pwd"})).unwrap();
    crate::settings::write_json(&path.with_extension("pinned.json"), &["Test"]).unwrap();
    let tabs = Terminals::open(cx).await;
    tabs.act(cx, |win, cx| win.click(("tab-recipient", 1usize), cx));
    tabs.act(cx, |win, cx| win.click("pinned-command-Test", cx));
    tabs.act(cx, |win, cx| {
        assert!(win.has_active_dialog(cx));
        tabs.workspace.read(cx).files[&1]
            .shell
            .clone()
            .unwrap()
            .update(cx, |s, _| s.epoch += 1);
        win.click("ok", cx);
    });
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn tab_selection_starts_direct_input_without_sending_the_draft(cx: &mut TestAppContext) {
    let tabs = Terminals::open(cx).await;
    let rx = &tabs.receivers;
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("keep this", cx);
        win.click_with_modifiers(
            ("tab", 2usize),
            Modifiers {
                platform: cx.platform_info().is_mac(),
                control: !cx.platform_info().is_mac(),
                ..Default::default()
            },
            cx,
        );
    });
    tabs.assert_live(cx, &[]);
    tabs.act(cx, |win, cx| win.click(("direct-selected", 0usize), cx));
    tabs.assert_live(cx, &[0, 2]);
    assert!(rx.iter().all(Receiver::is_empty));
    tabs.act(cx, |win, cx| {
        assert_eq!(tabs.workspace.read(cx).active, 0);
        assert!(win.find("command-caret").visible());
        win.press("h", cx);
        win.click("terminal-screen", cx);
    });
    tabs.assert_live(cx, &[]);
    tabs.act(cx, |win, cx| {
        win.press("i", cx);
        win.click("command-live", cx);
    });
    tabs.assert_live(cx, &[0, 2]);
    tabs.act(cx, |win, cx| win.press("escape", cx));
    tabs.assert_live(cx, &[]);
    assert_eq!(rx[0].try_recv().unwrap(), b"h");
    assert_eq!(rx[0].try_recv().unwrap(), b"i");
    assert_eq!(rx[2].try_recv().unwrap(), b"h");
    assert!(rx.iter().all(Receiver::is_empty));
    tabs.act(cx, |win, cx| {
        let w = tabs.workspace.read(cx);
        let draft = w.shell().unwrap().read(cx).draft.as_ref().unwrap();
        assert_eq!(draft.read(cx).value().as_str(), "keep this");
        win.click(("clear-tab-selection", 0usize), cx);
    });
    tabs.act(cx, |win, cx| {
        win.click_with_modifiers(
            ("tab", 1usize),
            Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
    });
    tabs.act(cx, |win, cx| win.click("command-targets", cx));
    tabs.act(cx, |win, cx| win.click("marked-recipients", cx));
    tabs.act(cx, |win, cx| {
        win.press("escape", cx);
        win.press("enter", cx);
    });
    assert_eq!(rx[0].try_recv().unwrap(), b"keep this\r");
    assert_eq!(rx[1].try_recv().unwrap(), b"keep this\r");
    assert!(rx[2].is_empty());
}

#[gpui_kit::test]
async fn tab_menu_targets_only_marked_terminals_and_shows_input_with_hidden_tabs(
    cx: &mut TestAppContext,
) {
    let tabs = Terminals::open(cx).await;
    tabs.act(cx, |win, cx| {
        tabs.workspace.update(cx, |w, cx| {
            let slot = w.files.get_mut(&1).unwrap();
            slot.shell = None;
            slot.terminal_tab = false;
            cx.notify();
        });
        win.click_with_modifiers(
            ("tab", 2usize),
            Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
    });
    tabs.act(cx, |win, cx| win.right_click(("tab", 2usize), cx));
    tabs.act(cx, |win, cx| {
        let mut menu = win.within("popup-menu");
        let title = format!(
            "{} · 2",
            itinavis::label("command.dispatch.direct_selected")
        );
        let item = menu.find_by_label(&title);
        menu.click(item.path().last().unwrap().clone(), cx);
    });
    tabs.assert_live(cx, &[0, 2]);
    tabs.act(cx, |win, cx| {
        win.press("a", cx);
        tabs.workspace.update(cx, |w, cx| {
            w.settings.show_tabs = false;
            cx.notify();
        });
    });
    tabs.assert_live(cx, &[0]);
    tabs.act(cx, |win, cx| {
        win.click(("tab-recipient", 0usize), cx);
    });
    tabs.assert_live(cx, &[]);
    tabs.act(cx, |win, cx| win.press("b", cx));
    let rx = &tabs.receivers;
    assert_eq!(rx[0].try_recv().unwrap(), b"a");
    assert_eq!(rx[2].try_recv().unwrap(), b"a");
    assert_eq!(rx[2].try_recv().unwrap(), b"b");
    assert!(rx.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn tab_recipients_change_without_switching_or_recording_direct_input(
    cx: &mut TestAppContext,
) {
    let tabs = Terminals::open(cx).await;
    let receivers = &tabs.receivers;
    let workspace = &tabs.workspace;
    tabs.act(cx, |win, cx| {
        for id in ["command-targets", "direct", "command-series"] {
            assert!(win.find(id).visible());
        }
        win.click("command-targets", cx);
    });
    tabs.act(cx, |win, cx| {
        assert!(win.find("selected-recipients").visible());
        win.click("command-targets", cx);
    });
    tabs.act(cx, |win, cx| {
        assert!(win.try_find("selected-recipients").is_none());
        win.click("command-series", cx);
        win.click(("tab-recipient", 1usize), cx);
    });
    tabs.act(cx, |win, cx| {
        assert_eq!(workspace.read(cx).active, 0);
        win.click("direct", cx);
    });
    tabs.act(cx, |win, cx| {
        assert!(win.find("command-caret").visible());
        win.press("x", cx);
    });
    assert_eq!(receivers[0].try_recv().unwrap(), b"x");
    assert_eq!(receivers[1].try_recv().unwrap(), b"x");
    assert!(receivers[2].is_empty());
    for id in [1usize, 2] {
        tabs.act(cx, |win, cx| win.click(("tab-recipient", id), cx));
    }
    tabs.act(cx, |win, cx| {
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
    tabs.act(cx, |win, cx| {
        assert!(win.try_find("command-live-text").is_none());
        win.right_click("command-live", cx);
    });
    tabs.act(cx, |win, cx| {
        for id in ["selected-recipients", "picker-direct", "picker-delivery"] {
            assert!(win.find(id).visible());
        }
        win.click(("destination", 1usize), cx);
        win.click(("destination", 2usize), cx);
        win.click("command-live", cx);
    });
    tabs.act(cx, |win, cx| {
        win.press("y", cx);
        win.press("escape", cx);
    });
    assert_eq!(receivers[0].try_recv().unwrap(), b"y");
    assert_eq!(receivers[1].try_recv().unwrap(), b"y");
    assert!(receivers[2].is_empty());
    tabs.act(cx, |win, cx| {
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
        cx.simulate_window_resize(tabs.window, size(px(width), px(560.)));
        tabs.act(cx, |win, _| {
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
