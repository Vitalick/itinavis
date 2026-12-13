use super::{Arc, LocalFiles, Location, Resume, Workspace, load, store};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

#[gpui_kit::test]
async fn mixed_snapshots_restore_disconnected_without_credentials_or_commands(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let location = folder.clone();
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(location, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let layout = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                w.create_tab(
                    0,
                    Some(crate::remote::channels::terminal_location()),
                    win,
                    cx,
                );
                let session =
                    crate::remote::Live::for_test("sensitive-session-name", folder.clone());
                let slot = w.files.get_mut(&w.active).unwrap();
                slot.session = Some(session);
                slot.terminal_tab = false;
                let snapshot = w.capture_layout(true, cx);
                assert_eq!(snapshot.groups[&0].selected, 1);
                let automatic = w.snapshot(cx);
                let group = &automatic.groups[&0];
                assert_eq!(group.tabs.len(), 2);
                assert!(matches!(
                    group.tabs[1].resume,
                    Some(Resume::Server {
                        profile: Some(1),
                        ..
                    })
                ));
                assert!(group.tabs[1].path.is_none());
                assert!(
                    !serde_json::to_string(&automatic)
                        .unwrap()
                        .contains("sensitive-session-name")
                );
                snapshot
            })
        })
        .unwrap();
    let path = temp.path().join("snapshots.json");
    store(&path, "example".into(), vec![layout]).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("sensitive-session-name"));
    let mut library = load(&path, &temp.path().join("no-catalog.json")).unwrap();
    let saved = library.get_mut("example").unwrap().pop().unwrap();
    cx.update_window(window, |_, _, cx| {
        w.update(cx, |w, cx| w.restore_named(vec![saved], cx))
    })
    .unwrap();
    cx.run_until_parked();
    let restored =
        cx.update(|cx| w.update(cx, |_, cx| Workspace::other_workspaces(cx).pop().unwrap()));
    cx.update(|cx| {
        let w = restored.read(cx);
        assert!(w.secondary_window);
        assert_eq!(w.files.len(), 2);
        assert_eq!(w.files[&0].pane.read(cx).folder().path, folder.path);
        let slot = &w.files[&w.active];
        assert!(matches!(
            slot.resume,
            Some(Resume::Server {
                profile: Some(1),
                caption: None,
                ..
            })
        ));
        assert!(slot.session.is_none() && slot.shell.is_none() && !w.connecting);
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("tab", 0usize)).visible());
    })
    .unwrap();
}
