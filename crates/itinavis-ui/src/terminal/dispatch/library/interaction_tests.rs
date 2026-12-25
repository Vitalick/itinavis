use crate::{Workspace, bind_keys, settings};
use gpui_kit::{AppContext, ScrollDelta, TestAppContext, point, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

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
        let panel = win.find("library-panel").bounds();
        assert!(win.find("server-list").bounds().bottom() <= panel.top());
        assert!(
            win.find("library-content").bounds().bottom()
                <= win.find("snippet.preview").bounds().top()
        );
        assert!(win.find("snippet.preview").bounds().size.height >= px(30.));
        assert_eq!(win.find("snippet.title").label(), Some("Git/Status"));
        assert_eq!(win.find("snippet.value").label(), Some("Folder path"));
        assert_eq!(win.find("snippet.insert").disabled(), Some(true));
        assert!(win.find("snippet.insert").bounds().bottom() <= panel.bottom());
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
        win.click("snippet.value", cx);
        win.input("my folder", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_ne!(win.find("snippet.insert").disabled(), Some(true));
        win.click("snippet.insert", cx);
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
        assert_eq!(win.find("snippet.prompt").value(), Some("Folder path"));
        assert!(win.try_find("snippet.insert").is_none());
        if win.find("snippet.prompt").bounds().bottom() > win.find("editor.save").bounds().top() {
            win.scroll(
                "snippet.name",
                ScrollDelta::Pixels(point(px(0.), px(-240.))),
                cx,
            );
            win.render_frame(cx);
        }
        win.click("snippet.prompt", cx);
        assert_eq!(
            win.find("snippet.prompt").focused(),
            Some(true),
            "prompt {:?}, footer {:?}",
            win.find("snippet.prompt").bounds(),
            win.find("editor.save").bounds()
        );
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
        win.click("editor.save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("snippet.value").label(), Some("Repository"));
        assert_eq!(win.find("snippet.insert").disabled(), Some(true));
        let saved: serde_json::Value = settings::read_json(&path).unwrap();
        assert_eq!(saved["Git/Status"]["body"], body);
        assert_eq!(saved["Git/Status"]["prompt"], "Repository");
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
