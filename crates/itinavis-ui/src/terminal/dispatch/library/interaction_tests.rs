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
        let heading = win.find("library-heading").bounds();
        for id in [
            "snippet.new",
            "snippet.import",
            "snippet-refresh",
            "pin-library",
        ] {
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
        win.click("snippet.select-all", cx);
        win.render_frame(cx);
        assert_eq!(library.read(cx).marked.len(), 4);
        let summary = win.find("snippet.count").bounds();
        assert!(summary.top() >= win.find("library-content").bounds().bottom());
        assert!(
            (summary.center().y - win.find("snippet.pin-marked").bounds().center().y).abs()
                <= px(1.)
        );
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
        assert!(clear.bounds().right() <= win.find("snippet.delete-marked").bounds().left());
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
        assert!(win.try_find("snippet.count").is_none());
        win.click("check-folder-Git", cx);
        win.render_frame(cx);
        assert_eq!(win.find("check-command-Git/Status").checked(), Some(true));
        assert_eq!(win.find("check-command-Git/History").checked(), Some(true));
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
        win.click("saved-command-Git/Status", cx);
        win.click("saved-command-Git/Status", cx);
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
