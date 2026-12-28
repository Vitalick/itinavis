use super::{ServerView, Workspace};
use crate::bind_keys;
use gpui_kit::{
    AppContext, ScrollDelta, TestAppContext, component::WindowExt, point, px, size,
    test::TestWindowExt,
};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

#[gpui_kit::test]
async fn resize_server_list_from_either_side_and_restore_its_width(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1300.), px(820.)));
    let saved: ServerView =
        serde_json::from_str(r#"{"visible":true,"pinned":true,"width":18}"#).unwrap();
    let restore = |state: ServerView, cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                w.restore_servers(state, false, win, cx);
                cx.notify();
            })
        })
        .unwrap();
        cx.run_until_parked();
    };
    for (right, pinned) in [(false, true), (true, false)] {
        restore(
            ServerView {
                right,
                pinned,
                ..saved
            },
            cx,
        );
        let (width, snapshot) = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let before = win.find("server-list").bounds();
                let edge = win.find("server-resize").bounds();
                if right {
                    assert_eq!(edge.left(), before.left());
                } else {
                    assert_eq!(edge.right(), before.right());
                }
                let start = edge.center();
                let offset = if right { -83. } else { 83. };
                win.drag(start, point(start.x + px(offset), start.y), cx);
                win.render_frame(cx);
                let width = win.find("server-list").bounds().size.width;
                assert!((width - before.size.width - px(83.)).abs() <= px(1.));
                let saved = serde_json::to_string(&workspace.read(cx).server_view).unwrap();
                (width, saved)
            })
            .unwrap();
        restore(saved, cx);
        restore(serde_json::from_str(&snapshot).unwrap(), cx);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("server-list").bounds().size.width, width);
            win.click("server-resize", cx);
            win.press(if right { "right" } else { "left" }, cx);
            win.render_frame(cx);
            assert!(win.find("server-list").bounds().size.width < width);
            win.double_click("server-resize", cx);
            win.render_frame(cx);
            assert_eq!(
                win.find("server-list").bounds().size.width,
                win.rem_size() * 18.
            );
        })
        .unwrap();
    }

    // A fast drag can deliver just one move before the button is released.
    for (right, pinned) in [(false, true), (true, true), (false, false), (true, false)] {
        restore(
            ServerView {
                right,
                pinned,
                width: super::MIN_WIDTH,
                ..saved
            },
            cx,
        );
        cx.update_window(window, |_, win, cx| {
            use gpui_kit::{
                MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
            };
            win.render_frame(cx);
            let minimum = win.find("server-list").bounds().size.width;
            let direction: f32 = if right { -1. } else { 1. };
            // The release can be farther than the only move, even past the minimum.
            for (movement, release, extra) in [(96., 96., 96.), (-45., -80., 16.), (-10., -50., 0.)]
            {
                let edge = win.find("server-resize").bounds();
                let start = point(edge.left() + px(1.), edge.center().y);
                let position = |delta: f32| point(start.x + px(direction * delta), start.y);
                let button = MouseButton::Left;
                win.simulate_mouse_move(start, cx);
                win.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position: start,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                win.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        pressed_button: Some(button),
                        position: position(movement),
                        ..Default::default()
                    }),
                    cx,
                );
                win.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position: position(release),
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                assert_eq!(
                    win.find("server-list").bounds().size.width,
                    minimum + px(extra),
                    "right={right}, pinned={pinned}, release={release}"
                );
            }
        })
        .unwrap();
    }

    // Narrowing the window constrains the displayed width without overwriting
    // the user's preference. Widening restores it with no further interaction.
    restore(ServerView { width: 40, ..saved }, cx);
    let resize_window = |width, cx: &mut TestAppContext| {
        cx.simulate_window_resize(window, size(px(width), px(720.)));
        cx.run_until_parked();
    };
    resize_window(560., cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("server-list").bounds().right() < px(560.));
        win.click("server-resize", cx);
    })
    .unwrap();
    resize_window(1300., cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(
            win.find("server-list").bounds().size.width,
            win.rem_size() * 40.
        );
    })
    .unwrap();
    resize_window(560., cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let panel = win.find("server-list").bounds();
        let edge = win.find("server-resize").bounds().center();
        win.drag(edge, point(edge.x - px(30.), edge.y), cx);
        win.render_frame(cx);
        assert!(win.find("server-list").bounds().size.width < panel.size.width);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn empty_window_keeps_both_tools_and_requires_a_draft_for_insertion(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let path = crate::settings::config_file("terminal-commands.json").unwrap();
    let write_commands = |count: usize| {
        let mut commands = serde_json::json!({
            "A":"echo 1", "B":"echo 2", "C":"echo 3", "D":"echo 4", "Tools/Echo":"echo 5"
        });
        for i in 5..count {
            commands[format!("Z/Command {i:02}")] = "pwd".into();
        }
        std::fs::write(&path, serde_json::to_vec(&commands).unwrap()).unwrap();
    };
    write_commands(5);
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::init_workspace(folder, true, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1100.), px(760.)));
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("server-button").visible());
            assert!(win.find("commands-library").visible());
            win.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    click(cx, "server-button");
    click(cx, "commands-library");
    click(cx, "server-button");
    workspace.update(cx, |w, cx| {
        w.server_view.width = super::MIN_WIDTH;
        cx.notify();
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let new = win.find("snippet.new").bounds();
        let import = win.find("snippet.import").bounds();
        let refresh = win.find("snippet-refresh").bounds();
        let folder = win.find("snippet.new-folder").bounds();
        assert_eq!(new.right(), folder.left());
        assert_eq!(folder.right(), import.left());
        assert_eq!(new.center().y, folder.center().y);
        assert_eq!(new.top(), import.top());
        assert_eq!(new.center().y, refresh.center().y);
        assert_eq!(import.right(), refresh.left());
        assert!(refresh.right() <= win.find("library-panel").bounds().right());
    })
    .unwrap();
    for (count, last) in [
        (55, "saved-command-Z/Command 54"),
        (40, "saved-command-Z/Command 39"),
    ] {
        write_commands(count);
        click(cx, "snippet-refresh");
        let (toolbar, last_row) = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.try_find("snippet-prev").is_none());
                assert!(win.try_find("snippet-next").is_none());
                assert!(win.find("saved-command-A").visible());
                assert!(win.find("saved-command-Tools/Echo").visible());
                let toolbar = win.find("snippet-refresh").bounds();
                win.scroll(
                    "library-content",
                    ScrollDelta::Pixels(point(px(0.), px(-2400.))),
                    cx,
                );
                win.render_frame(cx);
                assert_eq!(win.find("snippet-refresh").bounds(), toolbar);
                assert!(win.find(last).visible());
                (toolbar, win.find(last).bounds())
            })
            .unwrap();
        click(cx, last);
        click(cx, "snippet.back");
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("snippet-refresh").bounds(), toolbar);
            assert!(win.find(last).visible());
            assert_eq!(win.find(last).bounds(), last_row);
        })
        .unwrap();
    }
    click(cx, "snippet-refresh");
    click(cx, "saved-folder-Tools");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("saved-command-Tools/Echo").is_none());
    })
    .unwrap();
    click(cx, "saved-folder-Tools");
    click(cx, "saved-command-Tools/Echo");
    let check = |cx: &mut TestAppContext, empty: bool| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(workspace.read(cx).files.is_empty(), empty);
            assert_eq!(win.find("snippet.send").disabled(), Some(true));
            assert!(win.try_find("server-list").is_none());
            assert!(win.find("library-panel").visible());
            assert_ne!(win.find("snippet.edit").disabled(), Some(true));
            assert!(win.find("saved-command-Tools/Echo").visible());
            assert!(win.try_find("snippet.preview").is_none());
            assert!(win.find("snippet.toggle-preview").visible());
            assert!(win.try_find("editor.save").is_none());
            assert!(win.try_find("snippet.insert").is_none());
            assert_eq!(win.find("snippet.run").disabled() == Some(true), empty);
        })
        .unwrap();
    };
    check(cx, true);
    click(cx, "snippet.edit");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        assert!(win.find("snippet.body").visible());
        let select_all = if cx.platform_info().is_mac() {
            "cmd-a"
        } else {
            "ctrl-a"
        };
        win.press(select_all, cx);
        win.input("echo updated", cx);
        win.render_frame(cx);
        assert!(win.try_find("snippet.prompt").is_none());
        win.click("snippet.insert-param", cx);
        win.render_frame(cx);
        assert!(win.find("snippet.prompt").visible());
        win.press(
            if cx.platform_info().is_mac() {
                "cmd-z"
            } else {
                "ctrl-z"
            },
            cx,
        );
        win.render_frame(cx);
        assert!(win.try_find("snippet.prompt").is_none());
    })
    .unwrap();
    click(cx, "ok");
    let saved: serde_json::Value = crate::settings::read_json(&path).unwrap();
    assert_eq!(saved["Tools/Echo"], "echo updated");
    let panel_visible = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx));
            assert!(win.try_find("snippet.preview").is_none());
            win.try_find("library-panel").is_some()
        })
        .unwrap();
    if !panel_visible {
        click(cx, "commands-library");
    }
    click(cx, "pin-library");
    click(cx, "saved-command-Tools/Echo");
    click(cx, "empty-files");
    check(cx, false);
    let layout = |cx: &mut TestAppContext, editing| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.has_active_dialog(cx), editing);
            assert_eq!(win.try_find("snippet.body").is_some(), editing);
            assert!(win.try_find("snippet.insert").is_none());
            assert!(win.find("saved-command-Tools/Echo").visible());
            let w = workspace.read(cx);
            (
                win.find("library-panel").bounds(),
                win.find(("pane", w.group(w.active))).bounds(),
            )
        })
        .unwrap()
    };
    let before = layout(cx, false);
    for (button, editing) in [
        ("snippet.edit", true),
        ("cancel", false),
        ("snippet.new", true),
        ("cancel", false),
        ("saved-command-Tools/Echo", false),
    ] {
        click(cx, button);
        assert_eq!(layout(cx, editing), before);
    }
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| w.close_tab(w.active, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    check(cx, true);
    click(cx, "snippet.back");
    let import = temp.path().join("sessions.toml");
    std::fs::write(
        &import,
        "name='Test'\n[[commands]]\nname='Location'\nbody='pwd'\n[[commands]]\nname='A'\nbody='echo imported'",
    )
    .unwrap();
    click(cx, "snippet.import");
    cx.simulate_path_prompt_response(|_| Some(vec![import]));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            win.within("library-panel")
                .find_by_label("TOML · Location")
                .visible()
        );
    })
    .unwrap();
    assert_eq!(
        crate::settings::read_json::<serde_json::Value>(&path).unwrap(),
        saved
    );
    click(cx, "imported-command-A");
    click(cx, "snippet.edit");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("delete").is_none());
        assert!(win.try_find("snippet.insert").is_none());
    })
    .unwrap();
    // Saving a temporary name over a persistent command needs a separate confirmation.
    click(cx, "ok");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find_all("dialog").len(), 2);
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        crate::settings::read_json::<serde_json::Value>(&path).unwrap(),
        saved
    );
    click(cx, "cancel");
    click(cx, "imported-command-Location");
    click(cx, "snippet.edit");
    click(cx, "ok");
    let updated: serde_json::Value = crate::settings::read_json(&path).unwrap();
    assert_eq!(updated["Location"], "pwd");
    assert_eq!(updated["A"], saved["A"]);
    let menu_action = |cx: &mut TestAppContext, action: &str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.right_click("saved-command-Location", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let mut menu = win.within("popup-menu");
            let item = menu.find_by_label(&itinavis::label(action));
            menu.click(item.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    menu_action(cx, "snippet.edit");
    click(cx, "cancel");
    menu_action(cx, "snippet.pin_toolbar");
    cx.update(|cx| assert_eq!(workspace.read(cx).pinned_commands(cx), ["Location"]));
    menu_action(cx, "snippet.unpin_toolbar");
    cx.update(|cx| assert!(workspace.read(cx).pinned_commands(cx).is_empty()));
    menu_action(cx, "snippet.pin_toolbar");
    menu_action(cx, "snippet.delete");
    click(cx, "cancel");
    assert_eq!(
        crate::settings::read_json::<serde_json::Value>(&path).unwrap(),
        updated
    );
    cx.update(|cx| assert_eq!(workspace.read(cx).pinned_commands(cx), ["Location"]));
    menu_action(cx, "snippet.delete");
    click(cx, "ok");
    cx.update(|cx| assert!(workspace.read(cx).pinned_commands(cx).is_empty()));
    let pins: Vec<String> =
        crate::settings::read_json(&path.with_extension("pinned.json")).unwrap();
    assert!(pins.is_empty());
    assert_eq!(
        crate::settings::read_json::<serde_json::Value>(&path).unwrap(),
        saved
    );
    click(cx, "saved-command-A");
    click(cx, "close-library");
    click(cx, "commands-library");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("snippet.preview").is_none());
        assert!(win.try_find("snippet.body").is_none());
    })
    .unwrap();
    click(cx, "commands-library");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("library-panel").is_none());
        assert!(win.find("server-button").visible());
        assert!(win.find("commands-library").visible());
        workspace.update(cx, |w, cx| {
            w.settings.bars.rail = false;
            cx.notify();
        });
        win.render_frame(cx);
        assert!(win.try_find("workspace-rail").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn sidebar_can_stack_and_pin_both_tools_independently(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1400.), px(920.)));
    cx.run_until_parked();
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(id, cx);
            win.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    // Both tools float by default. Switching off either one must keep focus
    // inside the other tool even if neither of them has been pinned.
    for (first, second) in [
        ("server-button", "commands-library"),
        ("commands-library", "server-button"),
    ] {
        click(cx, first);
        click(cx, second);
        let draft = cx.update(|cx| workspace.read(cx).command_library.clone().unwrap());
        click(cx, first);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let w = workspace.read(cx);
            assert!(
                w.server_focus.contains_focused(win, cx),
                "lost sidebar focus after {first}"
            );
            assert_eq!(w.servers_visible(), second == "server-button", "{first}");
            assert_eq!(
                w.server_view.commands_visible,
                second == "commands-library",
                "{first}"
            );
            assert_eq!(
                w.command_library.as_ref().unwrap().entity_id(),
                draft.entity_id()
            );
            assert!(
                win.find(if w.servers_visible() {
                    "server-list"
                } else {
                    "library-panel"
                })
                .visible()
            );
        })
        .unwrap();
        click(cx, second);
        workspace.update(cx, |w, _| {
            assert!(!w.servers_visible() && !w.server_view.commands_visible);
        });
    }
    click(cx, "server-button");
    click(cx, "commands-library");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let a = win.find("server-list").bounds();
        let b = win.find("library-panel").bounds();
        assert_eq!(a.left(), b.left());
        assert!(a.bottom() <= b.top() && a.size.height > px(150.) && b.size.height > px(150.));
    })
    .unwrap();
    click(cx, "pin-library");
    click(cx, "pin-servers");
    workspace.update(cx, |w, _| {
        assert!(w.server_view.commands_pinned && w.server_view.pinned);
        assert!(w.servers_visible() && w.server_view.commands_visible);
    });
    click(cx, "server-button");
    workspace.update(cx, |w, _| {
        assert!(!w.servers_visible() && w.server_view.commands_visible)
    });
    click(cx, "commands-library");
    workspace.update(cx, |w, _| assert!(!w.server_view.commands_visible));
}
