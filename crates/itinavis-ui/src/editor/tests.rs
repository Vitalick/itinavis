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
    let file = folder.at(folder.path.join("letters.txt"));
    std::fs::write(&file.path, "abc").unwrap();
    let start = folder.clone();
    let (_main, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(start, win, cx))
            })
        })
        .await
        .unwrap();
    cx.update(|cx| {
        owner.update(cx, |w, cx| {
            w.present_document(Document::open(file.clone()).unwrap(), cx)
        })
    });
    cx.run_until_parked();
    let (window, view) = cx.update(|cx| owner.read(cx).editor.clone().unwrap());
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        win.render_frame(cx);
        assert!(win.find("doc_save").visible());
        view.update(cx, |s, cx| {
            s.add(Document::open(file.clone()).unwrap(), win, cx);
            assert_eq!(s.tabs.len(), 1);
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
    })
    .unwrap();
}
