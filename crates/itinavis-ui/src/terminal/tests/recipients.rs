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
        Self::open_count(cx, 3).await
    }

    async fn open_count(cx: &mut TestAppContext, count: usize) -> Self {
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
                for _ in 1..count {
                    w.create_tab(w.active, None, win, cx);
                }
                for id in 0..count {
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

    fn split_right(&self, cx: &mut TestAppContext, tab: usize) {
        self.act(cx, |win, cx| {
            self.workspace.update(cx, |w, cx| {
                w.layout.split(0, tab, crate::SplitAxis::Columns);
                w.groups.get_mut(&0).unwrap().tabs.retain(|id| *id != tab);
                w.groups.insert(tab, crate::tabs::Group::new(tab));
                w.select_tab(0, win, cx);
            });
        });
    }

    fn toggle_checks(&self, cx: &mut TestAppContext, ids: &[usize]) {
        self.act(cx, |win, cx| {
            win.click("command-targets", cx);
            for &id in ids {
                win.click(("destination", id), cx);
            }
            win.click("command-targets", cx);
        });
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

    fn send_here(&self, cx: &mut TestAppContext, target: (&'static str, usize)) {
        self.act(cx, |win, cx| win.right_click(target, cx));
        self.act(cx, |win, cx| {
            let mut menu = win.within("popup-menu");
            let item = menu.find_by_label(&itinavis::label("command.dispatch.send_here"));
            menu.click(item.path().last().unwrap().clone(), cx);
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

// Test the painted terminal cells, not just the surrounding preview box.
fn has_screen_color(win: &Window, color: u32) -> bool {
    win.painted_quads()
        .iter()
        .any(|q| q.background.as_solid() == Some(gpui_kit::rgb(color).into()))
}

fn drag_outside(win: &mut Window, handle: (&'static str, usize), cx: &mut App) {
    use gpui_kit::{MouseButton, MouseDownEvent, PlatformInput, point, test::TestEventExt};
    let start = win.find(handle).bounds().center();
    win.simulate_mouse_move(start, cx);
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: start,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    for position in [start + point(px(14.), px(0.)), point(px(1400.), px(240.))] {
        win.pointer_move(position, Some(MouseButton::Left), cx);
        win.render_frame(cx);
    }
}

#[gpui_kit::test]
async fn previewing_a_terminal_keeps_the_pty_and_recipient_until_drop(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, MouseUpEvent, PlatformInput, point};
    let tabs = Terminals::open(cx).await;
    tabs.split_right(cx, 2);
    let shell = cx.update(|cx| tabs.workspace.read(cx).files[&0].shell.clone().unwrap());
    let original = cx.update(|cx| shell.read(cx).parser.screen().size());
    let outside = point(px(1400.), px(240.));
    let button = MouseButton::Left;
    for (handle, cancel) in [("tab", true), ("grip", true), ("grip", false)] {
        tabs.act(cx, |win, cx| {
            shell.update(cx, |s, cx| {
                s.parser
                    .process(b"\x1b[H\x1b[48;2;41;53;67mBuild ready\x1b[m");
                s.display.invalidate();
                cx.notify();
            });
            drag_outside(win, (handle, 0), cx);
        });
        let preview = cx.update(|cx| {
            cx.windows()
                .into_iter()
                .find(|h| *h != tabs.window)
                .unwrap()
        });
        cx.update_window(preview, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("detached-content").visible());
            assert!(has_screen_color(win, 0x293543));
            shell.update(cx, |s, cx| {
                s.parser
                    .process(b"\x1b[H\x1b[48;2;42;53;67mBuild done!\x1b[m");
                s.display.invalidate();
                cx.notify();
            });
            win.render_frame(cx);
            assert!(has_screen_color(win, 0x2a3543));
            assert!(win.find(("terminal-caption", 0usize)).visible());
            assert!(win.find("command-footer").visible());
            assert!(win.find(("recipient-underline", 0usize)).visible());
            assert!(win.find(("tab-command-target", 0usize)).visible());
            assert!(win.find(("tab-status", 0usize)).bounds().size.width > win.rem_size());
            assert_eq!(shell.read(cx).parser.screen().size(), original);
            assert_eq!(
                tabs.workspace.read(cx).files[&0].shell.as_ref(),
                Some(&shell)
            );
        })
        .unwrap();
        tabs.act(cx, |win, cx| {
            if cancel {
                win.press("escape", cx);
            }
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position: outside,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        });
        assert!(tabs.receivers.iter().all(Receiver::is_empty));
        if cancel {
            tabs.assert_draft_targets(cx, &[0]);
            cx.update(|cx| assert_eq!(cx.windows().len(), 1));
        } else {
            cx.update(|cx| {
                assert!(!tabs.workspace.read(cx).files.contains_key(&0));
                let target = Workspace::workspaces(cx)
                    .find(|w| w.entity_id() != tabs.workspace.entity_id())
                    .unwrap();
                let w = target.read(cx);
                assert_eq!(w.files[&w.active].shell.as_ref(), Some(&shell));
                assert_eq!(w.files.len(), 2);
            });
            cx.update_window(preview, |_, win, cx| {
                win.render_frame(cx);
                assert!(has_screen_color(win, 0x2a3543));
                win.press("x", cx);
            })
            .unwrap();
            assert_eq!(tabs.receivers[0].try_recv().unwrap(), b"x");
        }
    }
}

#[gpui_kit::test]
async fn file_command_bar_uses_its_folder_and_preserves_terminal_recipients(
    cx: &mut TestAppContext,
) {
    crate::settings::write_json(
        &crate::settings::config_file("terminal-commands.json").unwrap(),
        &serde_json::json!({"Local":"echo saved>saved.txt"}),
    )
    .unwrap();
    let tabs = Terminals::open(cx).await;
    tabs.split_right(cx, 2);
    let path = tabs._dir.path().join("working folder");
    cx.simulate_window_resize(tabs.window, size(px(1800.), px(840.)));
    std::fs::create_dir(&path).unwrap();
    tabs.act(cx, |win, cx| {
        tabs.workspace.update(cx, |w, cx| {
            w.create_tab(
                0,
                Some(Location {
                    source: Arc::new(LocalFiles),
                    path: path.clone(),
                }),
                win,
                cx,
            );
        });
    });
    let file = cx.update(|cx| tabs.workspace.read(cx).active);
    tabs.act(cx, |win, cx| {
        // An explicit request on a file tab must end when we switch tabs.
        win.press("ctrl-shift-m", cx);
    });
    tabs.act(cx, |win, cx| {
        assert!(win.find("command-recipients").visible());
        win.press("escape", cx);
        win.click(("tab", 0usize), cx);
    });
    tabs.toggle_checks(cx, &[1, 2]);
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("terminal draft", cx);
        win.click(("tab", file), cx);
    });
    for right in [false, true] {
        tabs.act(cx, |win, cx| {
            assert!(win.try_find("terminal-command").is_none());
            assert!(win.try_find("command-audience").is_none());
            assert_eq!(win.find(("cwd", file)).label(), path.to_str());
            if right {
                win.right_click(("local-command", file), cx);
            } else {
                win.click(("cwd", file), cx);
            }
        });
        tabs.act(cx, |win, cx| {
            let menu = win.within("popup-menu");
            for key in [
                "terminal.directory.here",
                "terminal.local.options",
                "properties.copy_path",
                "command.history_clear",
            ] {
                assert!(menu.find_by_label(&itinavis::label(key)).visible());
            }
            win.click(("command-copy-path", file), cx);
        });
        cx.update(|cx| {
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                path.to_str()
            )
        });
    }
    tabs.act(cx, |win, cx| {
        tabs.workspace.update(cx, |w, cx| {
            w.server_view.commands_pinned = true;
            w.toggle_library(win, cx);
        });
    });
    tabs.act(cx, |win, cx| win.double_click("saved-command-Local", cx));
    assert_eq!(
        std::fs::read_to_string(path.join("saved.txt"))
            .unwrap()
            .trim(),
        "saved"
    );
    tabs.act(cx, |win, cx| win.right_click("saved-command-Local", cx));
    tabs.act(cx, |win, cx| {
        let mut menu = win.within("popup-menu");
        let insert = menu.find_by_label(&itinavis::label("snippet.insert"));
        menu.click(insert.path().last().unwrap().clone(), cx);
    });
    tabs.act(cx, |win, cx| {
        assert_eq!(
            win.find(tabs.workspace.read(cx).command_input_id(file))
                .value(),
            Some("echo saved>saved.txt")
        );
        win.press("ctrl-down", cx);
        win.press(crate::tests::SELECT_ALL_TEXT, cx);
        win.input("echo local>result.txt", cx);
        win.press("enter", cx);
    });
    assert_eq!(
        std::fs::read_to_string(path.join("result.txt"))
            .unwrap()
            .trim(),
        "local"
    );
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
    tabs.act(cx, |win, cx| win.click(("tab", 0usize), cx));
    tabs.act(cx, |win, cx| {
        assert_eq!(tabs.workspace.read(cx).active, 0);
        win.click("command-targets", cx);
        for id in 0usize..3 {
            assert_eq!(win.find(("destination", id)).checked(), Some(id != 0));
        }
        win.press("escape", cx);
    });
    tabs.act(cx, |win, cx| {
        assert!(win.find("command-audience").visible());
        win.click("terminal-command", cx);
        win.press("enter", cx);
    });
    for id in [1, 2] {
        assert_eq!(tabs.receivers[id].try_recv().unwrap(), b"terminal draft\r");
    }
    assert!(tabs.receivers[0].is_empty());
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
    tabs.toggle_checks(cx, &[2, 0]);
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
        win.click("command-targets", cx);
        win.click("send-series", cx);
        win.press("escape", cx);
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
        win.click("command-targets", cx);
        win.click("send-simultaneous", cx);
        win.press("escape", cx);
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
    tabs.toggle_checks(cx, &[2, 0]);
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
    tabs.toggle_checks(cx, &[1, 0]);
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
async fn tab_menu_preserves_draft_and_paused_direct_input(cx: &mut TestAppContext) {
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
        assert!(win.try_find(("direct-selected", 0usize)).is_none());
        assert!(win.try_find(("clear-tab-selection", 0usize)).is_none());
        assert!(win.find(("tab-close", 2usize)).visible());
        assert!(win.find(("tab-add", 0usize)).visible());
    });
    tabs.assert_draft_targets(cx, &[0]);
    tabs.send_here(cx, ("tab", 2));
    tabs.assert_draft_targets(cx, &[0, 2]);
    assert!(rx.iter().all(Receiver::is_empty));
    tabs.act(cx, |win, cx| {
        let w = tabs.workspace.read(cx);
        assert_eq!(w.active, 0);
        let draft = w.shell().unwrap().read(cx).draft.as_ref().unwrap();
        assert_eq!(draft.read(cx).value().as_str(), "keep this");
        win.click("terminal-command", cx);
        win.press("enter", cx);
    });
    assert_eq!(rx[0].try_recv().unwrap(), b"keep this\r");
    assert_eq!(rx[2].try_recv().unwrap(), b"keep this\r");
    tabs.act(cx, |win, cx| {
        win.click("direct", cx);
        win.press("h", cx);
        win.click("terminal-screen", cx);
        assert!(tabs.workspace.read(cx).groups[&0].marked.is_empty());
        // The next range starts at the active tab, not the previous recipient.
        win.click_with_modifiers(("tab", 1usize), Modifiers::shift(), cx);
        assert_eq!(tabs.workspace.read(cx).groups[&0].marked, [0, 1].into());
    });
    assert_eq!(rx[0].try_recv().unwrap(), b"h");
    assert_eq!(rx[2].try_recv().unwrap(), b"h");
    tabs.assert_live(cx, &[]);
    tabs.send_here(cx, ("tab", 1));
    tabs.assert_live(cx, &[]);
    tabs.assert_draft_targets(cx, &[0, 1]);
    tabs.act(cx, |win, cx| {
        assert!(win.find("command-live").visible());
        assert!(win.try_find("command-caret").is_none());
        assert!(rx.iter().all(Receiver::is_empty));
        win.click("command-live", cx);
    });
    tabs.assert_live(cx, &[0, 1]);
    tabs.act(cx, |win, cx| {
        win.press("i", cx);
        win.press("escape", cx);
    });
    assert_eq!(rx[0].try_recv().unwrap(), b"i");
    assert_eq!(rx[1].try_recv().unwrap(), b"i");
    assert!(rx.iter().all(Receiver::is_empty));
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
    tabs.send_here(cx, ("tab", 2));
    tabs.assert_draft_targets(cx, &[0, 2]);
    tabs.act(cx, |win, cx| win.click("direct", cx));
    tabs.assert_live(cx, &[0, 2]);
    tabs.act(cx, |win, cx| {
        win.press("a", cx);
        tabs.workspace.update(cx, |w, cx| {
            w.settings.show_tabs = false;
            cx.notify();
        });
    });
    tabs.assert_live(cx, &[0]);
    tabs.toggle_checks(cx, &[0]);
    tabs.assert_live(cx, &[]);
    tabs.act(cx, |win, cx| win.press("b", cx));
    let rx = &tabs.receivers;
    assert_eq!(rx[0].try_recv().unwrap(), b"a");
    assert_eq!(rx[2].try_recv().unwrap(), b"a");
    assert_eq!(rx[2].try_recv().unwrap(), b"b");
    assert!(rx.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn pinch_targets_only_the_terminal_under_the_pointer(cx: &mut TestAppContext) {
    use gpui_kit::{OperatingSystem, PinchEvent, PlatformInfo, PlatformInput, TouchPhase};

    cx.set_platform_info(PlatformInfo {
        os: OperatingSystem::Windows,
        ..MAC
    });
    let tabs = Terminals::open_count(cx, 2).await;
    tabs.split_right(cx, 1);
    let [left, right] = cx.update(|cx| {
        let w = tabs.workspace.read(cx);
        [0, 1].map(|id| w.files[&id].shell.clone().unwrap())
    });
    let fonts = |cx: &App| [&left, &right].map(|shell| shell.read(cx).appearance.size.pixels());
    let original = cx.update(|cx| fonts(cx));
    tabs.act(cx, |win, cx| {
        for shell in [&left, &right] {
            shell.update(cx, |s, _| {
                for n in 1..=100 {
                    s.parser.process(format!("line {n}\r\n").as_bytes());
                }
            });
        }
        win.focus(&left.read(cx).focus.clone(), cx);
        win.within(("pane", 1usize)).hover("terminal-screen", cx);
    });
    for (delta, larger) in [(0.25, true), (-0.5, false)] {
        tabs.act(cx, |win, cx| {
            let position = win
                .within(("pane", 1usize))
                .find("terminal-screen")
                .bounds()
                .center();
            for (phase, delta) in [
                (TouchPhase::Started, 0.),
                (TouchPhase::Moved, delta),
                (TouchPhase::Ended, 0.),
            ] {
                win.dispatch_event(
                    PlatformInput::Pinch(PinchEvent {
                        position,
                        phase,
                        delta,
                        ..Default::default()
                    }),
                    cx,
                );
            }
            win.render_frame(cx);
            win.simulate_next_frame(cx);
            assert!(left.read(cx).focus.is_focused(win));
            assert_eq!(fonts(cx)[0], original[0]);
            if larger {
                assert!(fonts(cx)[1] > original[1]);
            } else {
                assert!(fonts(cx)[1] < original[1]);
            }
            for shell in [&left, &right] {
                assert_eq!(shell.read(cx).parser.screen().scrollback(), 0);
            }
        });
    }
    tabs.act(cx, |win, cx| {
        win.within(("pane", 1usize)).click("terminal-screen", cx);
        win.press("ctrl-0", cx);
        assert_eq!(fonts(cx), original);
    });
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn recipient_panes_keep_their_sessions_and_draft_through_drag_and_close(
    cx: &mut TestAppContext,
) {
    use crate::{Layout, SplitAxis, tabs::Group};
    let tabs = Terminals::open_count(cx, 7).await;
    let name = |id| {
        format!(
            "production-cluster-01.long-subdomain.example.org / build agents / deployment terminal {id}"
        )
    };
    tabs.act(cx, |_, cx| {
        tabs.workspace.update(cx, |w, cx| {
            w.settings.confirm_close_tab = true;
            w.layout = Layout::Pane(0);
            w.layout.split(0, 1, SplitAxis::Columns);
            w.layout.split(0, 3, SplitAxis::Rows);
            w.layout.split(1, 2, SplitAxis::Rows);
            w.groups = (0..4).map(|id| (id, Group::new(id))).collect();
            w.groups.get_mut(&3).unwrap().tabs.extend(4..7);
            for id in 3..7 {
                w.files.get_mut(&id).unwrap().title = Some(name(id));
            }
            cx.notify();
        });
    });
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("echo intact", cx);
        win.click("command-targets", cx);
        win.click("command-clear", cx);
        win.press("escape", cx);
    });
    tabs.send_here(cx, ("grip", 3));
    let check = |cx: &mut TestAppContext, order: &[usize]| {
        tabs.act(cx, |win, cx| {
            assert_eq!(tabs.workspace.read(cx).tab_pane_order(), order);
            win.click("command-targets", cx);
        });
        tabs.act(cx, |win, cx| {
            let mut last = None;
            for (index, &group) in order.iter().enumerate() {
                let pane = format!("{} {}", itinavis::label("command.dispatch.pane"), index + 1);
                let handle = win.find(("grip", group));
                assert!(handle.label().unwrap().starts_with(&pane));
                assert_eq!(handle.bounds().size.width, win.rem_size() * 1.25);
                assert_eq!(handle.bounds().size.height, win.rem_size() * 2.);
                let heading = win.find(("group", group));
                assert!(heading.label().unwrap().starts_with(&pane));
                assert_eq!(heading.checked(), Some(group == 3));
                let y = heading.bounds().top();
                assert!(last.is_none_or(|old| old < y));
                last = Some(y);
            }
            for id in 3..7 {
                let row = win.find(("destination", id));
                assert_eq!(row.checked(), Some(true));
                assert_eq!(row.label(), Some(name(id).as_str()));
            }
            win.press("escape", cx);
        });
    };
    check(cx, &[0, 1, 3, 2]);
    cx.simulate_window_resize(tabs.window, size(px(336.), px(480.)));
    tabs.act(cx, |win, cx| win.click("command-targets", cx));
    tabs.act(cx, |win, cx| {
        let count = crate::controls::count_label(
            4,
            [
                "command.dispatch.terminal_one",
                "command.dispatch.terminal_few",
                "command.dispatch.terminal_many",
            ],
        );
        assert_eq!(
            win.find("selected-recipients").label(),
            Some(count.as_str())
        );
        let popup = win.find("command-recipients").bounds();
        let top = win.find("active").bounds().top();
        assert!(win.try_find("marked-recipients").is_none());
        for (id, key) in [
            ("all", "common.select_all"),
            ("command-clear", "common.clear_all"),
        ] {
            assert_eq!(win.find(id).label(), Some(itinavis::label(key).as_str()));
        }
        for id in ["active", "visible", "all", "command-clear"] {
            let button = win.find(id);
            assert!(button.visible() && button.label().is_some(), "{id}");
            let b = button.bounds();
            assert_eq!(b.top(), top);
            assert!(
                b.left() >= popup.left() && b.right() <= popup.right(),
                "{id} {b:?} in {popup:?}"
            );
        }
        let note = win.find("recipient-note").bounds();
        assert!(note.bottom() <= popup.bottom());
        assert!(note.top() >= win.find("send-series").bounds().bottom());
        let row = win.find(("group", 0usize)).bounds();
        win.scroll(
            ("group", 0usize),
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-180.))),
            cx,
        );
        assert!(win.find(("group", 0usize)).bounds().top() < row.top());
        assert_eq!(win.find("recipient-note").bounds(), note);
        assert_eq!(win.find("active").bounds().top(), top);
        win.press("escape", cx);
    });
    cx.simulate_window_resize(tabs.window, size(px(1200.), px(720.)));
    tabs.act(cx, |win, cx| {
        win.drag_to(("grip", 1usize), ("body", 3usize), cx)
    });
    check(cx, &[0, 3, 1, 2]);
    tabs.act(cx, |win, cx| win.click(("tab-close", 0usize), cx));
    tabs.act(cx, |win, cx| win.click("ok", cx));
    check(cx, &[1, 3, 2]);
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.press("enter", cx);
    });
    for rx in &tabs.receivers[3..] {
        assert_eq!(rx.try_recv().unwrap(), b"echo intact\r");
    }
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn pane_recipients_skip_closed_locked_and_file_tabs_and_recheck_open_menus(
    cx: &mut TestAppContext,
) {
    let tabs = Terminals::open_count(cx, 5).await;
    tabs.act(cx, |win, cx| {
        tabs.workspace.update(cx, |w, cx| {
            w.files.get_mut(&1).unwrap().terminal_tab = false;
            w.files[&2]
                .shell
                .as_ref()
                .unwrap()
                .update(cx, |s, _| s.closed = true);
            w.lock_dialog(3, false, win, cx);
        });
    });
    tabs.act(cx, |win, cx| {
        for field in ["guard-password", "guard-repeat"] {
            win.click(field, cx);
            win.input("sample", cx);
        }
        win.click("ok", cx);
    });
    tabs.act(cx, |win, cx| win.hover(("tab", 3usize), cx));
    cx.background_executor
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    tabs.act(cx, |win, cx| {
        assert!(win.try_find("terminal-thumbnail").is_none());
        assert!(tabs.workspace.read(cx).locked(3, cx));
        win.right_click(("grip", 0usize), cx);
    });
    tabs.act(cx, |win, cx| {
        tabs.workspace.read(cx).files[&4]
            .shell
            .clone()
            .unwrap()
            .update(cx, |s, _| s.epoch += 1);
        let mut menu = win.within("popup-menu");
        let item = menu.find_by_label(&itinavis::label("command.dispatch.send_here"));
        menu.click(item.path().last().unwrap().clone(), cx);
    });
    tabs.act(cx, |win, _| {
        assert!(win.try_find(("tab-command-target", 4usize)).is_none())
    });
    tabs.send_here(cx, ("grip", 0));
    tabs.act(cx, |win, cx| {
        win.click("command-targets", cx);
        for id in 0usize..5 {
            let row = win.try_find(("destination", id));
            if matches!(id, 0 | 4) {
                assert_eq!(row.unwrap().checked(), Some(true));
            } else {
                assert!(row.is_none());
            }
        }
    });
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
    tabs.act(cx, |win, cx| {
        tabs.workspace.read(cx).files[&3]
            .shell
            .clone()
            .unwrap()
            .update(cx, |s, _| {
                s.parser.process(b"\x1b[48;2;41;53;67mprivate");
            });
        win.press("escape", cx);
        drag_outside(win, ("tab", 3), cx);
    });
    let preview = cx.update(|cx| {
        cx.windows()
            .into_iter()
            .find(|h| *h != tabs.window)
            .unwrap()
    });
    cx.update_window(preview, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("terminal-drag-locked").visible());
        assert!(!has_screen_color(win, 0x293543));
    })
    .unwrap();
    tabs.act(cx, |win, cx| win.press("escape", cx));
}

#[gpui_kit::test]
async fn recipient_tree_keeps_collapsed_targets_and_remembers_only_delivery_order(
    cx: &mut TestAppContext,
) {
    let tabs = Terminals::open(cx).await;
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("draft", cx);
        win.click("command-targets", cx);
        assert!(win.try_find("command-series").is_none());
        assert!(!Settings::read().stagger_commands);
        let group = win.find(("group", 0usize)).bounds();
        let first = win.find(("destination", 0usize)).bounds();
        let second = win.find(("destination", 1usize)).bounds();
        assert_eq!(group.left(), first.left());
        assert_eq!(first.left(), second.left());
        assert_eq!(
            first.center().y - group.center().y,
            second.center().y - first.center().y
        );
        win.click(("recipient-terminal", 1usize), cx);
        assert_eq!(win.find(("group", 0usize)).indeterminate(), Some(true));
        win.click(("recipient-folder", 0usize), cx);
        assert!(win.try_find(("destination", 0usize)).is_none());
        assert_eq!(win.find(("group", 0usize)).indeterminate(), Some(true));
        win.click(("group", 0usize), cx);
        assert_eq!(win.find(("group", 0usize)).checked(), Some(true));
        win.click("command-clear", cx);
        assert_eq!(win.find(("group", 0usize)).checked(), Some(false));
        win.click("all", cx);
        win.click(("recipient-folder", 0usize), cx);
        for id in 0usize..3 {
            assert_eq!(win.find(("destination", id)).checked(), Some(true));
        }
        win.click("send-series", cx);
        assert!(Settings::read().stagger_commands);
        assert!(!Settings::read().serial);
        win.press("escape", cx);
    });
    tabs.assert_draft_targets(cx, &[0, 1, 2]);
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
    let reopened = Terminals::open(cx).await;
    reopened.act(cx, |win, cx| {
        win.click("command-targets", cx);
        assert_eq!(win.find("send-series").checked(), Some(true));
        assert_eq!(win.find(("destination", 1usize)).checked(), Some(false));
        win.click("send-simultaneous", cx);
        assert!(!Settings::read().stagger_commands);
    });
}

#[gpui_kit::test]
async fn send_options_are_independent_and_reselecting_keeps_the_mode(cx: &mut TestAppContext) {
    let tabs = Terminals::open(cx).await;
    tabs.act(cx, |win, cx| {
        win.click("command-targets", cx);
        let mac = cx.platform_info().is_mac();
        for (id, keys) in [
            ("send-enter", "Enter"),
            ("send-modified-enter", "Ctrl+Enter"),
        ] {
            assert_eq!(
                win.find(id).label(),
                Some(itinavis::shortcut(keys).as_str())
            );
        }
        let buttons = [
            "send-enter",
            "send-modified-enter",
            "send-simultaneous",
            "send-series",
        ];
        let initial = buttons.map(|id| win.find(id).bounds());
        for (button, modified, sequential) in [
            ("send-enter", false, false),
            ("send-modified-enter", true, false),
            ("send-series", true, true),
            ("send-series", true, true),
            ("send-simultaneous", true, false),
        ] {
            win.click(button, cx);
            assert_eq!(initial, buttons.map(|id| win.find(id).bounds()), "{button}");
            for (id, selected) in [
                ("send-enter", !modified),
                ("send-modified-enter", modified),
                ("send-simultaneous", !sequential),
                ("send-series", sequential),
            ] {
                assert_eq!(win.find(id).checked(), Some(selected), "{id}");
            }
        }
        win.press("escape", cx);
        win.click("terminal-command", cx);
        win.input("pwd", cx);
        win.press(if mac { "cmd-enter" } else { "ctrl-enter" }, cx);
    });
    assert_eq!(tabs.receivers[0].try_recv().unwrap(), b"pwd\r");
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn manual_picks_replace_active_and_active_resets_the_audience(cx: &mut TestAppContext) {
    let tabs = Terminals::open(cx).await;
    tabs.act(cx, |win, cx| {
        win.click("command-targets", cx);
        assert!(win.try_find("marked-recipients").is_none());
        assert_eq!(win.find("active").checked(), Some(true));
        assert_eq!(win.find(("destination", 0usize)).checked(), Some(true));
        win.click(("destination", 1usize), cx);
        assert_eq!(win.find("active").checked(), Some(false));
        assert_eq!(win.find(("destination", 0usize)).checked(), Some(false));
        win.click(("destination", 2usize), cx);
        win.click("send-simultaneous", cx);
        win.press("escape", cx);
    });
    tabs.assert_draft_targets(cx, &[1, 2]);
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("pwd", cx);
        win.press("enter", cx);
    });
    assert!(tabs.receivers[0].is_empty());
    for id in [1, 2] {
        assert_eq!(tabs.receivers[id].try_recv().unwrap(), b"pwd\r");
    }
    tabs.act(cx, |win, cx| {
        win.click("command-targets", cx);
        assert_eq!(win.find("active").checked(), Some(false));
        win.click("command-clear", cx);
        assert_eq!(win.find(("group", 0usize)).checked(), Some(false));
        win.click(("destination", 0usize), cx);
        assert_eq!(win.find("active").checked(), Some(false));
        win.click("all", cx);
        assert_eq!(win.find(("group", 0usize)).checked(), Some(true));
        win.click("active", cx);
        assert_eq!(win.find("active").checked(), Some(true));
        win.press("escape", cx);
    });
    tabs.assert_draft_targets(cx, &[0]);
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("date", cx);
        win.press("enter", cx);
    });
    assert_eq!(tabs.receivers[0].try_recv().unwrap(), b"date\r");
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn recipient_picker_allows_keyboard_selection_without_sending(cx: &mut TestAppContext) {
    let tabs = Terminals::open(cx).await;
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("draft", cx);
        win.press("ctrl-shift-m", cx);
    });
    tabs.act(cx, |win, cx| {
        for _ in 0..10 {
            win.press("tab", cx);
            if win.find(("destination", 1usize)).focused() == Some(true) {
                break;
            }
        }
        assert_eq!(win.find(("destination", 1usize)).focused(), Some(true));
        win.press("space", cx);
        assert_eq!(win.find(("destination", 1usize)).checked(), Some(true));
        win.press("escape", cx);
        assert!(win.try_find("selected-recipients").is_none());
    });
    tabs.assert_draft_targets(cx, &[1]);
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn pane_and_marked_recipient_actions_use_distinct_scopes(cx: &mut TestAppContext) {
    let tabs = Terminals::open(cx).await;
    tabs.act(cx, |win, cx| {
        tabs.workspace.update(cx, |w, cx| {
            w.separate_terminal(2, 0, crate::SplitAxis::Columns, win, cx);
            w.select_tab(0, win, cx);
        });
    });
    let right = cx.update(|cx| tabs.workspace.read(cx).group(2));
    tabs.send_here(cx, ("grip", right));
    tabs.assert_draft_targets(cx, &[2]);
    tabs.act(cx, |win, cx| {
        win.click_with_modifiers(("tab", 1usize), Modifiers::shift(), cx);
        win.click_with_modifiers(("tab", 2usize), Modifiers::shift(), cx);
        let w = tabs.workspace.read(cx);
        assert!(w.groups[&0].marked.is_empty());
        assert_eq!(w.groups[&right].marked, [2].into());
        win.click_with_modifiers(("tab", 1usize), Modifiers::shift(), cx);
        assert!(tabs.workspace.read(cx).groups[&right].marked.is_empty());
    });
    tabs.assert_draft_targets(cx, &[2]);
    tabs.send_here(cx, ("tab", 1));
    tabs.assert_draft_targets(cx, &[0, 1]);
    tabs.act(cx, |win, cx| {
        win.click("command-targets", cx);
        assert!(win.try_find("marked-recipients").is_none());
        assert_eq!(win.find(("group", right)).checked(), Some(false));
        win.click(("group", right), cx);
        assert_eq!(win.find(("group", right)).checked(), Some(true));
        win.click(("destination", 0usize), cx);
        assert_eq!(win.find(("group", 0usize)).indeterminate(), Some(true));
        win.click(("group", 0usize), cx);
        assert_eq!(win.find(("group", 0usize)).checked(), Some(true));
        win.click(("group", 0usize), cx);
        assert_eq!(win.find(("group", 0usize)).checked(), Some(false));
        assert_eq!(win.find(("group", right)).checked(), Some(true));
        win.press("escape", cx);
    });
    tabs.assert_draft_targets(cx, &[2]);
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn terminal_icons_and_compact_dots_select_tabs_without_changing_recipients(
    cx: &mut TestAppContext,
) {
    let tabs = Terminals::open(cx).await;
    tabs.act(cx, |_, cx| {
        tabs.workspace.update(cx, |w, cx| {
            w.settings.tab_bar.width = crate::settings::TabWidth::Equal;
            cx.notify();
        });
    });
    tabs.toggle_checks(cx, &[1, 0]);
    tabs.act(cx, |win, cx| win.click("direct", cx));
    for (width, compact) in [(1200., false), (560., true), (1200., false)] {
        cx.simulate_window_resize(tabs.window, size(px(width), px(720.)));
        for id in [2usize, 1, 0] {
            tabs.act(cx, |win, cx| {
                let badge = win.find(("tab-status", id)).bounds();
                assert_eq!(badge.size.width < win.rem_size(), compact);
                let icon = if id == 2 {
                    "tab-terminal-icon"
                } else if win.try_find(("tab-receiving", id)).is_some() {
                    "tab-receiving"
                } else {
                    "tab-command-target"
                };
                assert_ne!(win.find((icon, id)).role(), Some(gpui_kit::Role::Button));
                win.click((if compact { "tab-status" } else { icon }, id), cx);
                assert_eq!(tabs.workspace.read(cx).active, id);
                for tab in 0usize..3 {
                    assert_eq!(
                        win.try_find(("recipient-underline", tab)).is_some(),
                        tab != 2
                    );
                }
            });
        }
        if compact {
            tabs.act(cx, |_, cx| {
                tabs.workspace.update(cx, |w, cx| {
                    w.settings.tab_bar.bottom = true;
                    cx.notify();
                })
            });
        }
    }
    tabs.act(cx, |win, cx| {
        let title = win.find(("recipient-underline", 1usize)).bounds();
        let tab = win.find(("tab", 1usize)).bounds();
        assert!(title.top() < tab.center().y && title.bottom() > tab.center().y);
        assert!(title.left() > win.find(("tab-status", 1usize)).bounds().left());
        win.click("command-live", cx);
        win.press("h", cx);
        win.press("escape", cx);
    });
    for id in [0, 1] {
        assert_eq!(tabs.receivers[id].try_recv().unwrap(), b"h");
    }
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
    tabs.act(cx, |win, cx| {
        win.click(("tab-terminal-icon", 2usize), cx);
        assert_eq!(tabs.workspace.read(cx).active, 2);
    });
    tabs.assert_draft_targets(cx, &[0, 1]);
}

#[gpui_kit::test]
async fn hover_observes_an_unread_terminal_without_activating_it(cx: &mut TestAppContext) {
    let tabs = Terminals::open(cx).await;
    let shell = cx.update(|cx| tabs.workspace.read(cx).files[&1].shell.clone().unwrap());
    tabs.act(cx, |win, cx| {
        win.click("command-targets", cx);
        win.click("visible", cx);
        win.press("escape", cx);
        shell.update(cx, |s, cx| {
            s.unread = true;
            s.parser.process(b"\x1b[48;2;41;53;67m12:00:00");
            cx.notify();
        });
        win.hover(("tab", 1usize), cx);
    });
    cx.background_executor
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    for second in [1, 2] {
        tabs.act(cx, |win, cx| {
            assert!(win.find("terminal-thumbnail").visible());
            assert!(has_screen_color(win, 0x293543 + (second - 1) * 0x10000));
            assert!(shell.read(cx).unread);
            assert_eq!(tabs.workspace.read(cx).active, 0);
            assert!(win.find(("recipient-underline", 0usize)).visible());
            assert!(win.try_find(("recipient-underline", 1usize)).is_none());
            shell.update(cx, |s, cx| {
                s.parser.process(
                    format!("\r\x1b[48;2;{};53;67m12:00:0{second}", 41 + second).as_bytes(),
                );
                cx.notify();
            });
        });
    }
    tabs.act(cx, |win, cx| win.hover(("body", 0usize), cx));
    tabs.act(cx, |win, _| {
        assert!(win.try_find("terminal-thumbnail").is_none())
    });
    tabs.split_right(cx, 1);
    for active in [0usize, 1] {
        tabs.act(cx, |win, cx| win.hover(("tab", active), cx));
        cx.background_executor
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        tabs.act(cx, |win, _| {
            assert!(win.try_find("terminal-thumbnail").is_none())
        });
    }
}

#[gpui_kit::test]
async fn visible_follows_displayed_tabs_until_manual_or_active_selection(cx: &mut TestAppContext) {
    let tabs = Terminals::open_count(cx, 4).await;
    tabs.split_right(cx, 3);
    let mode = |cx: &mut TestAppContext, button: &'static str| {
        tabs.act(cx, |win, cx| {
            win.click("command-targets", cx);
            win.click(button, cx);
            win.press("escape", cx);
        })
    };
    mode(cx, "visible");
    for id in [0usize, 1] {
        tabs.act(cx, |win, cx| win.click(("tab", id), cx));
        tabs.act(cx, |win, cx| {
            win.click("command-targets", cx);
            assert_eq!(win.find("visible").checked(), Some(true));
            for target in 0..4usize {
                let checked = target == id || target == 3;
                assert_eq!(win.find(("destination", target)).checked(), Some(checked));
                assert_eq!(
                    win.try_find(("recipient-underline", target)).is_some(),
                    checked
                );
            }
            win.press("escape", cx);
            win.click("terminal-command", cx);
            win.input("date", cx);
            win.press("enter", cx);
        });
        for target in [id, 3] {
            assert_eq!(tabs.receivers[target].try_recv().unwrap(), b"date\r");
        }
        assert!(tabs.receivers.iter().all(Receiver::is_empty));
    }
    tabs.act(cx, |win, cx| {
        win.click("direct", cx);
        win.click(("tab", 2usize), cx);
        win.click("command-live", cx);
        win.press("x", cx);
        win.press("escape", cx);
    });
    for target in [2, 3] {
        assert_eq!(tabs.receivers[target].try_recv().unwrap(), b"x");
    }
    mode(cx, "command-clear");
    tabs.act(cx, |win, cx| win.click(("tab", 0usize), cx));
    tabs.assert_draft_targets(cx, &[]);
    mode(cx, "active");
    tabs.act(cx, |win, cx| win.click(("tab", 3usize), cx));
    tabs.act(cx, |win, _| {
        assert!(win.find(("recipient-underline", 3usize)).visible())
    });
}

#[gpui_kit::test]
async fn only_active_follows_tab_changes_in_both_input_modes(cx: &mut TestAppContext) {
    let tabs = Terminals::open(cx).await;
    let check = |cx: &mut TestAppContext, active: bool, ids: &[usize]| {
        tabs.act(cx, |win, cx| {
            win.click("command-targets", cx);
            for option in [
                "send-series",
                "send-modified-enter",
                "send-simultaneous",
                "send-enter",
            ] {
                win.click(option, cx);
                assert_eq!(win.find("active").checked(), Some(active));
                for id in 0usize..3 {
                    assert_eq!(
                        win.find(("destination", id)).checked(),
                        Some(ids.contains(&id))
                    );
                }
            }
            win.press("escape", cx);
        });
    };
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("local", cx);
        win.click(("tab", 1usize), cx);
    });
    check(cx, true, &[1]);
    tabs.act(cx, |win, cx| {
        win.click("direct", cx);
        win.click(("tab", 2usize), cx);
    });
    check(cx, true, &[2]);
    tabs.act(cx, |win, cx| {
        win.click("command-live", cx);
        win.press("x", cx);
        win.press("escape", cx);
    });
    assert_eq!(tabs.receivers[2].try_recv().unwrap(), b"x");
    tabs.toggle_checks(cx, &[1]);
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("hostname", cx);
        win.click(("tab", 0usize), cx);
    });
    check(cx, false, &[1]);
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.press("enter", cx);
        win.click("direct", cx);
        win.click(("tab", 1usize), cx);
    });
    assert_eq!(tabs.receivers[1].try_recv().unwrap(), b"hostname\r");
    check(cx, false, &[1]);
    tabs.act(cx, |win, cx| {
        win.click("direct", cx);
        win.click("command-targets", cx);
        win.click(("group", 0usize), cx);
        win.press("escape", cx);
        win.click(("tab", 2usize), cx);
    });
    check(cx, false, &[0, 1, 2]);
    tabs.act(cx, |win, cx| {
        win.click("command-targets", cx);
        win.click("active", cx);
        win.press("escape", cx);
        win.click(("tab", 0usize), cx);
    });
    check(cx, true, &[0]);
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.press("enter", cx);
    });
    assert_eq!(tabs.receivers[0].try_recv().unwrap(), b"local\r");
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn tab_recipients_change_without_switching_or_recording_direct_input(
    cx: &mut TestAppContext,
) {
    let tabs = Terminals::open(cx).await;
    let receivers = &tabs.receivers;
    let workspace = &tabs.workspace;
    tabs.act(cx, |win, cx| {
        for id in ["command-targets", "direct"] {
            assert!(win.find(id).visible());
        }
        win.click("command-targets", cx);
    });
    tabs.act(cx, |win, cx| {
        assert!(win.find("selected-recipients").visible());
        win.click("send-series", cx);
        win.click("command-targets", cx);
    });
    tabs.act(cx, |win, _| {
        assert!(win.try_find("selected-recipients").is_none());
        assert!(win.try_find("command-series").is_none());
    });
    tabs.toggle_checks(cx, &[1, 0]);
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
    tabs.toggle_checks(cx, &[1, 2]);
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
        for id in [
            "selected-recipients",
            "send-enter",
            "send-modified-enter",
            "send-simultaneous",
            "send-series",
        ] {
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
        win.click("command-targets", cx);
        win.click("send-simultaneous", cx);
        win.press("escape", cx);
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

#[gpui_kit::test]
async fn saved_command_broadcast_returns_to_the_file_tab_after_cancel_or_delivery(
    cx: &mut TestAppContext,
) {
    crate::settings::write_json(
        &crate::settings::config_file("terminal-commands.json").unwrap(),
        &serde_json::json!({"Local":"cd nested", "Back":"cd ..", "All":"echo all"}),
    )
    .unwrap();
    let tabs = Terminals::open_count(cx, 2).await;
    let root = tabs._dir.path();
    std::fs::create_dir(root.join("nested")).unwrap();
    tabs.toggle_checks(cx, &[1]);
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.input("unsent", cx);
        tabs.workspace.update(cx, |w, cx| {
            w.settings.confirm_saved_broadcast = true;
            w.server_view.commands_pinned = true;
            w.toggle_library(win, cx);
            w.create_tab(
                0,
                Some(Location {
                    source: Arc::new(LocalFiles),
                    path: root.to_owned(),
                }),
                win,
                cx,
            );
        });
    });
    for (confirm, stagger) in [(false, false), (true, false), (true, true)] {
        tabs.act(cx, |win, cx| {
            tabs.workspace
                .update(cx, |w, _| w.settings.stagger_commands = stagger);
            assert!(win.try_find("terminal-command").is_none());
            win.click("saved-command-All", cx);
            win.press("shift-enter", cx);
        });
        tabs.act(cx, |win, cx| {
            assert!(win.has_active_dialog(cx));
            assert!(win.try_find("terminal-command").is_none());
            win.click(if confirm { "ok" } else { "cancel" }, cx);
        });
        if confirm {
            assert_eq!(tabs.receivers[0].try_recv().unwrap(), b"echo all\r");
            if stagger {
                assert!(tabs.receivers[1].is_empty());
                cx.background_executor
                    .advance_clock(std::time::Duration::from_millis(150));
                cx.run_until_parked();
            }
            assert_eq!(tabs.receivers[1].try_recv().unwrap(), b"echo all\r");
        }
        tabs.act(cx, |win, cx| {
            assert!(win.try_find("terminal-command").is_none());
            assert!(
                win.find(("local-command", tabs.workspace.read(cx).active))
                    .visible()
            );
            win.double_click("saved-command-Local", cx);
        });
        tabs.act(cx, |win, cx| {
            assert_eq!(
                tabs.workspace.read(cx).active_pane(cx).folder().path,
                root.join("nested")
            );
            win.double_click("saved-command-Back", cx);
        });
        assert!(tabs.receivers.iter().all(Receiver::is_empty));
    }
    tabs.act(cx, |win, cx| win.click(("tab", 0usize), cx));
    tabs.assert_draft_targets(cx, &[1]);
    tabs.act(cx, |win, cx| {
        win.click("terminal-command", cx);
        win.press("enter", cx);
    });
    assert_eq!(tabs.receivers[1].try_recv().unwrap(), b"unsent\r");
    assert!(tabs.receivers[0].is_empty());
}

#[gpui_kit::test]
async fn saved_command_stagger_waits_for_the_trailing_string_pause(cx: &mut TestAppContext) {
    use std::time::Duration;
    crate::settings::write_json(
        &crate::settings::config_file("terminal-commands.json").unwrap(),
        &serde_json::json!({"Keys": {"body": r"x\p", "options": {"send_string": true}}}),
    )
    .unwrap();
    let tabs = Terminals::open_count(cx, 2).await;
    tabs.act(cx, |win, cx| {
        tabs.workspace.update(cx, |w, cx| {
            w.settings.confirm_saved_broadcast = false;
            w.settings.stagger_commands = true;
            w.server_view.commands_pinned = true;
            w.toggle_library(win, cx);
        });
    });
    tabs.act(cx, |win, cx| {
        win.click("saved-command-Keys", cx);
        win.press("shift-enter", cx);
    });
    assert_eq!(tabs.receivers[0].try_recv().unwrap(), b"x");
    cx.background_executor
        .advance_clock(Duration::from_millis(1149));
    cx.run_until_parked();
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
    cx.background_executor
        .advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(tabs.receivers[1].try_recv().unwrap(), b"x");
    assert!(tabs.receivers.iter().all(Receiver::is_empty));
}

#[gpui_kit::test]
async fn saved_command_scopes_keep_the_draft_targets_and_parse_only_send_strings(
    cx: &mut TestAppContext,
) {
    use std::time::Duration;
    let path = crate::settings::config_file("terminal-commands.json").unwrap();
    crate::settings::write_json(
        &path,
        &serde_json::json!({
            "Literal": r"echo C:\new\test",
            "Keys": {"body": r"\e\t\b\r\n\p\\\v{{value}}", "options": {"send_string": true}},
        }),
    )
    .unwrap();
    let tabs = Terminals::open(cx).await;
    tabs.split_right(cx, 2);
    tabs.toggle_checks(cx, &[1]);
    tabs.act(cx, |win, cx| {
        tabs.workspace.update(cx, |w, cx| {
            w.settings.confirm_saved_broadcast = false;
            w.settings.stagger_commands = false;
            w.server_view.commands_pinned = true;
            w.toggle_library(win, cx);
        });
    });
    let sent = |ids: &[usize]| {
        for (i, rx) in tabs.receivers.iter().enumerate() {
            if ids.contains(&i) {
                assert_eq!(rx.try_recv().unwrap(), b"echo C:\\new\\test\r");
            }
            assert!(rx.is_empty());
        }
    };
    tabs.act(cx, |win, cx| {
        win.click("saved-command-Literal", cx);
        win.press("enter", cx);
    });
    sent(&[0]);
    tabs.act(cx, |win, cx| win.press("shift-enter", cx));
    sent(&[0, 1, 2]);
    tabs.assert_draft_targets(cx, &[1]);
    let scope = |cx: &mut TestAppContext, title: &str| {
        tabs.act(cx, |win, cx| win.right_click("saved-command-Literal", cx));
        tabs.act(cx, |win, cx| {
            let mut menu = win.within("popup-menu");
            let item = menu.find_by_label(&itinavis::label("snippet.send_to"));
            menu.hover(item.path().last().unwrap().clone(), cx);
        });
        cx.background_executor
            .advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
        tabs.act(cx, |win, cx| {
            let mut menu = win.within("submenu");
            let item = menu.find_by_label(&itinavis::label(title));
            menu.click(item.path().last().unwrap().clone(), cx);
        });
    };
    scope(cx, "snippet.send_visible");
    sent(&[0, 2]);
    scope(cx, "snippet.send_groups");
    tabs.act(cx, |win, cx| {
        win.click(("snippet.group", 0usize), cx);
        win.click("ok", cx);
    });
    sent(&[0, 1]);
    tabs.assert_draft_targets(cx, &[1]);
    tabs.act(cx, |win, cx| {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(r"x\n".into()));
        win.click("saved-command-Keys", cx);
        win.press("enter", cx);
    });
    tabs.act(cx, |win, cx| {
        win.input(r"y\t", cx);
        win.click("ok", cx);
    });
    assert_eq!(tabs.receivers[0].try_recv().unwrap(), b"\x1b\t\x08\r\n");
    cx.background_executor
        .advance_clock(Duration::from_millis(999));
    cx.run_until_parked();
    sent(&[]);
    cx.background_executor
        .advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(tabs.receivers[0].try_recv().unwrap(), br"\x\ny\t");
    sent(&[]);
}
