use crate::{Workspace, bind_keys, settings};
use gpui_kit::{
    AppContext, ScrollDelta, TestAppContext, component::WindowExt, point, px, size,
    test::TestWindowExt,
};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

#[gpui_kit::test]
async fn mark_ranges_and_delete_only_matching_saved_paths_after_confirmation(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let path = settings::config_file("terminal-commands.json").unwrap();
    let entries = serde_json::json!({
        "Docker/Status":"docker ps", "Git/Status":"git status", "Git/History":"git log", "Location":"pwd"
    });
    settings::write_json(&path, &entries).unwrap();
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
    cx.simulate_window_resize(window, size(px(1080.), px(840.)));
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        workspace.update(cx, |w, cx| {
            let state = serde_json::from_str(
                r#"{"width":16,"commands_visible":true,"commands_pinned":true}"#,
            )
            .unwrap();
            w.restore_servers(state, false, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let library = workspace.read(cx).command_library.clone().unwrap();
        assert!(win.try_find("snippet.check-all").is_none());
        let count = |win: &mut gpui_kit::Window, n: usize| {
            let expected =
                itinavis::label("common.marked_count").replace("{count}", &n.to_string());
            assert_eq!(win.find("snippet.count").label(), Some(expected.as_str()));
        };
        count(win, 0);
        win.click("saved-command-Location", cx);
        count(win, 1);
        assert!(win.try_find("snippet.check-all").is_none());
        win.click_with_modifiers(
            "saved-command-Git/Status",
            gpui_kit::Modifiers {
                control: true,
                ..Default::default()
            },
            cx,
        );
        count(win, 2);
        win.right_click("saved-command-Git/History", cx);
        count(win, 2);
        win.press("escape", cx);
        win.click("saved-command-Git/Status", cx);
        count(win, 1);
        assert_eq!(win.find("check-command-Git/Status").checked(), Some(true));
        assert_eq!(win.find("check-command-Location").checked(), Some(false));
        win.click("snippet.clear", cx);
        count(win, 0);
        win.click("snippet.check-mode", cx);
        let heading = win.find("library-heading").bounds();
        let gear = win.find("snippet.more").bounds();
        let order = win.find("snippet.order").bounds();
        let checks = win.find("snippet.check-mode").bounds();
        assert!(order.top() >= win.find("snippet.search").bounds().bottom());
        assert_eq!(order.center().y, checks.center().y);
        assert!(order.right() <= checks.left() && checks.right() <= heading.right());
        for id in [
            "snippet.new",
            "snippet.new-folder",
            "snippet.import",
            "snippet-refresh",
        ] {
            let item = win.find(id).bounds();
            assert!(item.left() >= heading.left() && item.right() <= gear.left());
            assert!(
                (item.center().y - gear.center().y).abs() <= px(1.),
                "{id}: {item:?}, {gear:?}"
            );
        }
        for id in ["snippet.more", "pin-library", "close-library"] {
            let rect = win.find(id).bounds();
            assert!(rect.top() >= heading.top() && rect.bottom() <= heading.bottom());
            assert!(rect.right() <= heading.right());
        }
        let select = win.find("snippet.select-all");
        assert_eq!(
            select.label(),
            Some(itinavis::label("common.select_all").as_str())
        );
        assert_eq!(
            select.bounds().top(),
            win.find("snippet.clear").bounds().top()
        );
        let list_top = win.find("library-content").bounds().top();
        win.click("snippet.select-all", cx);
        win.render_frame(cx);
        assert_eq!(win.find("library-content").bounds().top(), list_top);
        assert_eq!(library.read(cx).marked.len(), 4);
        let summary = win.find("snippet.count").bounds();
        assert!(summary.bottom() <= win.find("library-content").bounds().top());
        let trash = win.find("snippet.delete-marked").bounds();
        assert_eq!(win.find("snippet.send").disabled(), Some(true));
        for id in ["snippet.send", "snippet.pin-marked", "snippet.edit"] {
            let item = win.find(id).bounds();
            assert!(
                (item.center().y - trash.center().y).abs() <= px(1.),
                "{id}: {item:?}, {trash:?}"
            );
            assert!(item.right() <= trash.left());
        }
        assert!(trash.bottom() <= summary.top());
        let check = win.find("snippet.check-all").bounds();
        let select = win.find("snippet.select-all").bounds();
        let clear = win.find("snippet.clear");
        assert_eq!(
            clear.label(),
            Some(itinavis::label("common.clear_all").as_str())
        );
        assert!((check.center().y - select.center().y).abs() <= px(1.));
        assert!(check.right() <= select.left());
        assert_eq!(select.right(), clear.bounds().left());
        let pin = win.find("snippet.pin-marked").bounds();
        assert!(clear.bounds().right() <= pin.left() || clear.bounds().bottom() <= pin.top());
        assert!(trash.right() <= heading.right());
        let list = win.find("library-content").bounds();
        let row = win.find("saved-command-Git/Status").bounds();
        assert!(
            row.right() >= list.right() - win.rem_size(),
            "{row:?} {list:?}"
        );
        assert!(
            (check.center().x - win.find("check-folder-Git").bounds().center().x).abs() <= px(1.)
        );
        assert_eq!(win.find("snippet.select-all").disabled(), Some(true));
        assert_eq!(win.find("snippet.check-all").checked(), Some(true));
        assert!(win.try_find("snippet.run").is_none());
        win.click("snippet.clear", cx);
        win.render_frame(cx);
        assert_eq!(win.find("library-content").bounds().top(), list_top);
        assert!(library.read(cx).marked.is_empty());
        win.click("check-folder-Git", cx);
        win.render_frame(cx);
        assert_eq!(win.find("check-command-Git/Status").checked(), Some(true));
        assert_eq!(win.find("check-command-Git/History").checked(), Some(true));
        assert_eq!(win.find("snippet.edit").disabled(), Some(true));
        win.click("check-command-Git/History", cx);
        win.render_frame(cx);
        assert_eq!(library.read(cx).marked.len(), 1);
        assert_ne!(win.find("snippet.edit").disabled(), Some(true));
        win.click("snippet.clear", cx);
        win.click("saved-command-Docker/Status", cx);
        win.click_with_modifiers(
            "saved-command-Git/Status",
            gpui_kit::Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
        win.render_frame(cx);
        assert_eq!(library.read(cx).marked.len(), 3);
        assert!(library.read(cx).selection().is_none());
        assert!(win.try_find("snippet.run").is_none());
        win.click("snippet.clear", cx);
        win.click("saved-folder-Docker", cx);
        win.render_frame(cx);
        assert!(win.try_find("saved-command-Docker/Status").is_none());
        win.click("snippet.search", cx);
        win.input("status", cx);
        win.render_frame(cx);
        win.click("snippet.check-all", cx);
        win.render_frame(cx);
        assert_eq!(library.read(cx).marked.len(), 2);
        win.click("snippet.clear", cx);
        win.click("snippet.check-mode", cx);
        win.render_frame(cx);
        win.click("snippet.select-all", cx);
        win.render_frame(cx);
        assert_eq!(library.read(cx).marked.len(), 2);
        assert_eq!(win.find("snippet.check-all").checked(), Some(true));
        win.click("snippet.pin-marked", cx);
        assert_eq!(library.read(cx).pinned.len(), 2);
        win.click("snippet.delete-marked", cx);
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        assert!(win.find("confirm-command-Git/Status").visible());
        assert!(win.find("confirm-command-Docker/Status").visible());
        assert!(win.try_find("confirm-command-Git/History").is_none());
        win.click("cancel", cx);
        win.render_frame(cx);
        assert_eq!(library.read(cx).saved.len(), 4);
        win.click("check-command-Git/Status", cx);
        win.click("check-command-Git/Status", cx);
        win.press("delete", cx);
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let saved: serde_json::Value = settings::read_json(&path).unwrap();
    assert_eq!(
        saved,
        serde_json::json!({"Git/History":"git log","Location":"pwd"})
    );
    cx.update(|cx| {
        let library = workspace
            .read(cx)
            .command_library
            .as_ref()
            .unwrap()
            .read(cx);
        assert!(library.marked.is_empty());
        assert!(library.pinned.is_empty());
    });
}

#[gpui_kit::test]
async fn search_preview_and_insert_in_a_narrow_pinned_sidebar(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let path = settings::config_file("terminal-commands.json").unwrap();
    let body = format!(
        "echo \"{{{{value}}}}\"\n\n  git diff --stat\n{}\tgit status\n",
        "echo test\n".repeat(12)
    );
    let mut entries = serde_json::json!({
        "Docker/Status": "docker ps",
        "Git/Status": {"body":body, "prompt":"Folder path"},
        "Location":"pwd",
    });
    // The chosen match lies outside the first viewport once the search is cleared.
    for i in 0..32 {
        entries[format!("Examples/Example {i:02}")] = "echo test".into();
    }
    settings::write_json(&path, &entries).unwrap();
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
    cx.simulate_window_resize(window, size(px(1080.), px(760.)));
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        workspace.update(cx, |w, cx| {
            let state = serde_json::from_str(r#"{"visible":true,"pinned":true,"width":14,"commands_visible":true,"commands_pinned":true}"#).unwrap();
            w.restore_servers(state, false, win, cx);
            cx.notify();
        });
    }).unwrap();
    cx.run_until_parked();
    let search = |cx: &mut TestAppContext, query: &str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("snippet.search", cx);
            win.press(
                if cx.platform_info().is_mac() {
                    "cmd-a"
                } else {
                    "ctrl-a"
                },
                cx,
            );
            if query.is_empty() {
                win.press("backspace", cx);
            } else {
                win.input(query, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("saved-command-Location").visible());
        win.click("saved-folder-Docker", cx);
        win.render_frame(cx);
        assert!(win.try_find("saved-command-Docker/Status").is_none());
    })
    .unwrap();
    search(cx, "sTaTus");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for name in ["Docker/Status", "Git/Status"] {
            assert_eq!(
                win.find(format!("saved-command-{name}")).label(),
                Some(name)
            );
        }
        assert!(win.try_find("saved-command-Location").is_none());
    })
    .unwrap();
    search(cx, "--stat");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("saved-command-Docker/Status").is_none());
        win.click("saved-command-Git/Status", cx);
        win.render_frame(cx);
        assert!(win.try_find("snippet.preview").is_none());
        assert!(win.try_find("snippet.value").is_none());
        let height = win.find("library-content").bounds().size.height;
        win.click("snippet.toggle-preview", cx);
        win.render_frame(cx);
        assert!(win.find("library-content").bounds().size.height < height);
        let panel = win.find("library-panel").bounds();
        assert!(win.find("server-list").bounds().bottom() <= panel.top());
        let selected = win.find("saved-command-Git/Status");
        assert!(selected.visible());
        assert_eq!(selected.checked(), Some(true));
        assert!(selected.bounds().bottom() <= win.find("library-content").bounds().bottom());
        assert!(
            win.find("library-content").bounds().bottom()
                <= win.find("snippet.preview").bounds().top()
        );
        assert!(win.find("snippet.preview").bounds().size.height >= px(30.));
        assert_eq!(win.find("snippet.title").label(), Some("Git/Status"));
        assert!(win.try_find("snippet.insert").is_none());
        assert!(win.find("snippet.run").bounds().bottom() <= panel.bottom());
        win.click("snippet.preview", cx);
        win.input("x", cx);
        win.scroll(
            "snippet.preview",
            ScrollDelta::Pixels(point(px(0.), px(-240.))),
            cx,
        );
        win.render_frame(cx);
        let library = workspace
            .read(cx)
            .command_library
            .as_ref()
            .unwrap()
            .read(cx);
        let preview = library.preview.read(cx);
        assert_eq!(preview.value().as_str(), body);
        assert!(preview.scroll_offset().y < px(0.));
        win.click("snippet.toggle-preview", cx);
        win.render_frame(cx);
        assert!(win.find("saved-command-Git/Status").visible());
        assert_eq!(win.find("saved-command-Git/Status").checked(), Some(true));
        win.click("snippet.run", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        assert_eq!(
            win.find("snippet.value").label(),
            Some("Folder path {{value}}")
        );
        assert_eq!(win.find("snippet.value").focused(), Some(true));
        win.input("discard", cx);
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        win.right_click("saved-command-Git/Status", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let insert = menu.find_by_label(&itinavis::label("snippet.insert"));
        menu.click(insert.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        assert_eq!(win.find("snippet.value").value().unwrap_or_default(), "");
        win.click("ok", cx);
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        win.click("snippet.value", cx);
        win.input("my folder", cx);
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    search(cx, "");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let row = win.find("saved-command-Git/Status");
        assert!(row.visible());
        assert_eq!(row.checked(), Some(true));
        assert!(win.find("saved-folder-Git").visible());
        assert_eq!(win.find("snippet.title").label(), Some("Git/Status"));
        let draft = workspace.read(cx).file_draft(cx).unwrap().read(cx);
        assert_eq!(
            draft.value().as_str(),
            body.replace("{{value}}", "my folder")
        );
        win.click("snippet.edit", cx);
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        assert_eq!(win.find("snippet.prompt").value(), Some("Folder path"));
        assert!(win.try_find("snippet.insert").is_none());
        assert!(win.find("snippet.prompt").bounds().bottom() <= win.find("ok").bounds().top());
    })
    .unwrap();
    for language in ["SH", "CMD", "PowerShell", "Bash"] {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("snippet.language", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let mut menu = win.within("popup-menu");
            let item = menu.find_by_label(language);
            menu.click(item.path().last().unwrap().clone(), cx);
        })
        .unwrap();
    }
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("snippet.prompt", cx);
        assert_eq!(win.find("snippet.prompt").focused(), Some(true));
        win.press(
            if cx.platform_info().is_mac() {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        win.input("Repository", cx);
        assert_eq!(win.find("snippet.prompt").value(), Some("Repository"));
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        assert!(win.try_find("snippet.preview").is_none());
        win.click("saved-command-Git/Status", cx);
        win.render_frame(cx);
        win.double_click("saved-command-Git/Status", cx);
        win.render_frame(cx);
        assert_eq!(
            win.find("snippet.value").label(),
            Some("Repository {{value}}")
        );
        win.click("cancel", cx);
        win.render_frame(cx);
        let saved: serde_json::Value = settings::read_json(&path).unwrap();
        assert_eq!(saved["Git/Status"]["body"], body);
        assert_eq!(saved["Git/Status"]["prompt"], "Repository");
        assert_eq!(saved["Git/Status"]["language"], "bash");
        assert_eq!(saved["Location"], "pwd");
        win.click("snippet-refresh", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("saved-command-Location").visible());
        assert!(win.try_find("saved-command-Docker/Status").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn marked_commands_paste_into_the_clicked_folder(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let path = settings::config_file("terminal-commands.json").unwrap();
    let data = serde_json::json!({"A/One":"1","A/Two":"2","B/Other":"3","C/Two":"keep"});
    settings::write_json(&path, &data).unwrap();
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
    cx.simulate_window_resize(window, size(px(1200.), px(840.)));
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        workspace.update(cx, |w, cx| {
            w.server_view.commands_pinned = true;
            w.toggle_library(win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    for (action, dest) in [("ctrl-x", "C"), ("ctrl-c", "C"), ("ctrl-x", "B")] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let library = workspace.read(cx).command_library.clone().unwrap();
            if !library.read(cx).show_checks {
                win.click("snippet.check-mode", cx);
                win.render_frame(cx);
            }
            win.click("check-folder-A", cx);
            assert_eq!(library.read(cx).marked.len(), 2);
            win.press(action, cx);
            win.render_frame(cx);
            win.click(format!("saved-folder-{dest}"), cx);
            assert_eq!(
                library.read(cx).current_key(cx).folder(),
                format!("{dest}/")
            );
            win.press("ctrl-v", cx);
            if action == "ctrl-x" && dest == "C" {
                assert_eq!(library.read(cx).status, Some("snippet.exists"));
                win.press("escape", cx);
                assert!(library.read(cx).clipboard.is_none());
            }
        })
        .unwrap();
        cx.run_until_parked();
        let saved: serde_json::Value = settings::read_json(&path).unwrap();
        assert_eq!(saved["C/Two"], "keep");
        assert_eq!(saved["B/Other"], "3");
        assert!(saved.get("One").is_none() && saved.get("Two").is_none());
        if dest == "B" {
            assert!(saved.get("A/One").is_none() && saved.get("A/Two").is_none());
            assert_eq!(saved["B/One"], "1");
            assert_eq!(saved["B/Two"], "2");
        } else if action == "ctrl-c" {
            assert_eq!(saved["A/One"], "1");
            assert_eq!(saved["A/Two"], "2");
            assert_eq!(saved["C/One"], "1");
            assert_eq!(saved["C/Two (2)"], "2");
        } else {
            assert_eq!(saved, data);
        }
    }
}

#[gpui_kit::test]
async fn command_tree_drag_rename_clipboard_and_properties(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, MouseButton, test::TestEventExt};
    use std::time::Duration;
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let path = settings::config_file("terminal-commands.json").unwrap();
    let data = serde_json::json!({"Host":"echo {{value}}","Git/Status":"git status","Ops/Tests/Check":"pwd"});
    settings::write_json(&path, &data).unwrap();
    settings::write_json(&path.with_extension("pinned.json"), &["Ops/Tests/Check"]).unwrap();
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
    cx.simulate_window_resize(window, size(px(1300.), px(840.)));
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        workspace.update(cx, |w, cx| {
            w.server_view.commands_pinned = true;
            w.toggle_library(win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    fn act(
        cx: &mut TestAppContext,
        window: gpui_kit::AnyWindowHandle,
        event: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App),
    ) {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            event(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    let wait = |cx: &mut TestAppContext| {
        cx.background_executor
            .advance_clock(Duration::from_millis(650));
        cx.run_until_parked();
    };
    let drag = |cx: &mut TestAppContext,
                from: &'static str,
                to: &'static str,
                inside: bool,
                allowed: bool| {
        act(cx, window, move |win, cx| {
            let start = win.find(from).bounds().center();
            let dest = win.find(to).bounds();
            let end = if inside {
                dest.center()
            } else {
                point(dest.center().x, dest.top() + px(1.))
            };
            win.change_modifiers(
                Modifiers {
                    control: true,
                    alt: true,
                    shift: true,
                    ..Default::default()
                },
                cx,
            );
            win.pointer_down(start, MouseButton::Left, cx);
            win.pointer_move(start + point(px(10.), px(0.)), Some(MouseButton::Left), cx);
            win.pointer_move(end, Some(MouseButton::Left), cx);
            assert!(cx.has_active_drag());
            assert_eq!(win.try_find("command-drop-target").is_some(), allowed);
            if allowed {
                let rect = win.find("command-drop-target").bounds();
                assert_eq!(rect.size.height >= dest.size.height * 0.5, inside);
            }
            win.pointer_up(end, MouseButton::Left, cx);
            win.change_modifiers(Modifiers::default(), cx);
        });
    };
    drag(
        cx,
        "saved-folder-Ops",
        "saved-folder-Ops/Tests",
        true,
        false,
    );
    drag(cx, "saved-folder-Ops", "saved-folder-Git", true, true);
    drag(
        cx,
        "saved-command-Git/Status",
        "saved-command-Host",
        false,
        true,
    );
    let load = || super::store::load(&path).unwrap();
    assert_eq!(load().ordered()[0], "Status");
    assert_eq!(load()["Git/Ops/Tests/Check"].body(), "pwd");
    act(cx, window, |win, cx| {
        win.click("saved-folder-Git/Ops", cx);
        win.press("f2", cx);
        win.input("Team", cx);
        win.press("enter", cx);
    });
    assert_eq!(load()["Git/Team/Tests/Check"].body(), "pwd");
    assert_eq!(super::Library::load_pinned(&path), ["Git/Team/Tests/Check"]);
    act(cx, window, |win, cx| {
        win.click("saved-command-Host", cx);
        win.click("command-name-Host", cx);
    });
    wait(cx);
    act(cx, window, |win, cx| {
        assert_eq!(win.find("snippet.rename").value(), Some("Host"));
        win.input("Discard", cx);
        win.press("escape", cx);
        assert!(win.try_find("snippet.rename").is_none());
        win.double_click("command-name-Host", cx);
    });
    wait(cx);
    act(cx, window, |win, cx| {
        assert!(win.try_find("snippet.rename").is_none());
        assert!(win.has_active_dialog(cx));
        win.click("cancel", cx);
    });
    act(cx, window, |win, cx| {
        win.click("saved-command-Host", cx);
        win.press("ctrl-alt-f", cx);
    });
    act(cx, window, |win, cx| {
        assert!(win.find("snippet.folder-path").visible());
        win.input("Empty", cx);
        win.click("ok", cx);
    });
    assert!(load().folders().contains("Empty/"));
    act(cx, window, |win, cx| {
        win.click("saved-command-Host", cx);
        win.press("ctrl-c", cx);
        win.click("saved-folder-Empty", cx);
        win.press("ctrl-v", cx);
    });
    assert_eq!(load()["Empty/Host"], load()["Host"]);
    act(cx, window, |win, cx| {
        win.click("saved-command-Status", cx);
        win.press("ctrl-x", cx);
        win.click("saved-folder-Empty", cx);
        win.press("ctrl-v", cx);
    });
    assert!(!load().contains_key("Status"));
    assert_eq!(load()["Empty/Status"].body(), "git status");
    act(cx, window, |win, cx| {
        win.press("alt-y", cx);
        assert_eq!(win.find("snippet.search").focused(), Some(true));
        win.press("alt-n", cx);
    });
    act(cx, window, |win, cx| {
        assert_eq!(win.find("snippet.name").value(), Some("Empty/"));
        win.click("cancel", cx);
    });
    act(cx, window, |win, cx| {
        win.click("saved-command-Empty/Status", cx);
        win.press("alt-enter", cx);
    });
    act(cx, window, |win, cx| win.click("snippet.function", cx));
    act(cx, window, |win, cx| {
        let mut menu = win.within("popup-menu");
        let item = menu.find_by_label(&itinavis::label("snippet.string"));
        menu.click(item.path().last().unwrap().clone(), cx);
    });
    act(cx, window, |win, cx| {
        win.click("snippet.sequences", cx);
        win.click("snippet.clear-body", cx);
        win.input(r"abc\r", cx);
        win.click("snippet.description", cx);
        win.input("Demo", cx);
        win.click("snippet.hide_tooltip", cx);
        win.click("ok", cx);
    });
    let entries = load();
    let saved = &entries["Empty/Status"];
    assert_eq!(saved.body(), r"abc\r");
    assert!(saved.options().send_string);
    assert_eq!(saved.options().description, "Demo");
    assert!(saved.tooltip("Status").is_none());
    let menu_action = |cx: &mut TestAppContext, key: &'static str| {
        act(cx, window, |win, cx| win.click("snippet.more", cx));
        act(cx, window, |win, cx| {
            let mut menu = win.within("popup-menu");
            let item = menu.find_by_label(&itinavis::label(key));
            if key == "snippet.order" {
                menu.hover(item.path().last().unwrap().clone(), cx);
            } else {
                menu.click(item.path().last().unwrap().clone(), cx);
            }
        });
    };
    menu_action(cx, "snippet.collapse_all");
    act(cx, window, |win, _| {
        assert!(win.try_find("saved-command-Empty/Status").is_none())
    });
    menu_action(cx, "snippet.expand_all");
    act(cx, window, |win, _| {
        assert!(win.find("saved-command-Empty/Status").visible());
        assert!(
            win.find("snippet.clear").bounds().right() <= win.find("snippet.cut").bounds().left()
        );
    });
    let order_action = |cx: &mut TestAppContext, current: &'static str, action: &'static str| {
        act(cx, window, |win, cx| win.click("snippet.order", cx));
        act(cx, window, |win, cx| {
            let mut menu = win.within("popup-menu");
            let checked = menu.find_by_label(&itinavis::label(current));
            assert_eq!(checked.checked(), Some(true));
            let item = menu.find_by_label(&itinavis::label(action));
            menu.click(item.path().last().unwrap().clone(), cx);
        });
    };
    order_action(cx, "snippet.manual", "snippet.logical");
    assert_eq!(load().tree.order, crate::sidebar_tree::TreeOrder::Logical);
    menu_action(cx, "snippet.order");
    wait(cx);
    act(cx, window, |win, cx| {
        let mut menu = win.within("submenu");
        let checked = menu.find_by_label(&itinavis::label("snippet.logical"));
        assert_eq!(checked.checked(), Some(true));
        let item = menu.find_by_label(&itinavis::label("snippet.manual"));
        menu.click(item.path().last().unwrap().clone(), cx);
    });
    assert_eq!(load().tree.order, crate::sidebar_tree::TreeOrder::Manual);
    assert!(!load().tree.manual.is_empty());
    order_action(cx, "snippet.manual", "server.catalog.reset_order");
    assert_eq!(
        load().tree.order,
        crate::sidebar_tree::TreeOrder::Alphabetic
    );
    assert!(load().tree.manual.is_empty());
    act(cx, window, |win, cx| {
        win.click("saved-folder-Empty", cx);
        win.press("delete", cx);
        assert!(win.find("confirm-command-Empty/Host").visible());
        win.click("ok", cx);
    });
    assert!(!load().folders().contains("Empty/"));
    assert!(load().contains_key("Host"));
}
