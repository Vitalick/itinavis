use super::{Arc, Document, LocalFiles, Location, Workspace, bind_keys};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, TestAppContext, component::WindowExt};
#[gpui_kit::test]
async fn document_window_reuses_tabs_and_guards_drafts(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let file = folder.at(folder.path.join("letters.js"));
    let body = format!("{}\nconst value = 42;", "// source\n".repeat(2400));
    std::fs::write(&file.path, &body).unwrap();
    let start = folder.clone();
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(start, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    for action in ["down", "f3"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(action, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    let target = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let target = owner.read(cx).preview.as_ref().unwrap().target;
            assert!(win.find("preview-edit").visible());
            win.click("preview-edit", cx);
            target
        })
        .unwrap();
    cx.run_until_parked();
    let view = cx.update(|cx| {
        let preview = owner.read(cx).preview.as_ref().unwrap();
        assert_eq!(preview.target, target);
        assert!(preview.editing);
        owner.read(cx).editor.clone().unwrap().downgrade()
    });
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        win.render_frame(cx);
        assert!(win.find("doc_save").visible());
        owner.update(cx, |w, cx| {
            let mut next = w.settings.clone();
            next.viewers.download_mib = 1;
            w.publish_settings(next, cx);
        });
        view.update(cx, |s, cx| {
            assert_eq!(s.rules.download_mib, 1);
            s.add(Document::open(file.clone()).unwrap(), win, cx);
            assert_eq!(s.tabs.len(), 1);
            assert_eq!(
                s.tabs[0].input.read(cx).language_name().as_ref(),
                "javascript"
            );
            assert_eq!(s.tabs[0].input.read(cx).value().as_ref(), body);
            s.toggle_mode(win, cx);
            assert!(s.preview.is_some());
            s.toggle_mode(win, cx);
            assert!(s.preview.is_none());
            s.add(Document::draft(folder), win, cx);
            assert_eq!(s.tabs.len(), 2);
            s.tabs[1]
                .input
                .update(cx, |i, cx| i.set_value("draft", win, cx));
            assert!(!s.close(true, win, cx));
            assert!(win.has_active_dialog(cx));
            win.close_dialog(cx);
            s.commit(Some("draft.txt".into()), win, cx);
        })
        .unwrap();
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(temp.path().join("draft.txt")).unwrap(),
        "draft"
    );
    cx.update(|cx| {
        assert!(
            view.upgrade()
                .unwrap()
                .read(cx)
                .tabs
                .iter()
                .all(|t| !t.dirty(cx))
        )
    });
    cx.set_platform_info(gpui_kit::PlatformInfo {
        os: gpui_kit::OperatingSystem::Mac,
        target: gpui_kit::PlatformTarget::Native,
    });
    for key in ["cmd-s", "ctrl-s"] {
        let before = std::fs::read_to_string(temp.path().join("draft.txt")).unwrap();
        cx.update_window(window, |_, win, cx| {
            win.activate_window();
            view.update(cx, |s, cx| {
                s.select(1, win, cx);
                s.tabs[1]
                    .input
                    .update(cx, |i, cx| i.set_value(key, win, cx));
            })
            .unwrap();
            win.press(key, cx);
            assert!(win.has_active_dialog(cx));
            assert_eq!(
                std::fs::read_to_string(temp.path().join("draft.txt")).unwrap(),
                before
            );
            win.render_frame(cx);
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            std::fs::read_to_string(temp.path().join("draft.txt")).unwrap(),
            key
        );
    }
    cx.update_window(window, |_, win, cx| {
        win.press("cmd-shift-s", cx);
        assert!(win.has_active_dialog(cx));
        win.close_dialog(cx);
        view.update(cx, |editor, cx| {
            editor.tabs[1]
                .input
                .update(cx, |i, cx| i.set_value("unfinished", win, cx));
        })
        .unwrap();
        owner.update(cx, |w, cx| {
            w.dismiss_preview();
            assert!(!w.request_exit(win, cx));
            assert!(win.has_active_dialog(cx));
        });
        win.render_frame(cx);
        win.click("exit-cancel", cx);
        owner.update(cx, |w, cx| w.show_documents(cx));
        assert_eq!(
            view.upgrade().unwrap().read(cx).tabs[1]
                .input
                .read(cx)
                .value()
                .as_ref(),
            "unfinished"
        );
    })
    .unwrap();
}
