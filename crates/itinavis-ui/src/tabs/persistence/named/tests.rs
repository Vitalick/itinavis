use super::{Arc, LocalFiles, Location, Resume, Workspace, load, store};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use itinavis_files_ui::{FileDesign, FileLayout};
use itinavis_plugins::Plugin;

#[test]
fn restored_terminals_require_the_exact_provider_and_terminal_core() {
    let local = Resume::Local {
        program: "test".into(),
        folder: None,
        emulation: Default::default(),
        missing: false,
    };
    assert_eq!(
        local.terminal_blocker_with(|p| p != Plugin::LocalTerminal),
        Some("local-terminal")
    );
    assert_eq!(
        local.terminal_blocker_with(|p| p != Plugin::Terminal),
        Some("terminal")
    );
    assert_eq!(local.terminal_blocker_with(|_| true), None);
    for (name, provider) in [
        ("Telnet/TLS", Plugin::Telnet),
        ("Telnet", Plugin::Telnet),
        ("Serial", Plugin::Serial),
        ("Raw TCP", Plugin::Raw),
        (
            if cfg!(windows) {
                "Named pipe"
            } else {
                "Unix socket"
            },
            Plugin::Raw,
        ),
    ] {
        let stream = Resume::Stream {
            protocol: name.into(),
            device: None,
            missing: false,
        };
        assert_eq!(
            stream.terminal_blocker_with(|p| p != provider),
            Some(provider.id())
        );
        assert_eq!(
            stream.terminal_blocker_with(|p| p != Plugin::Terminal),
            Some("terminal")
        );
        assert_eq!(
            stream.terminal_blocker_with(|p| p == Plugin::Terminal || p == provider),
            None
        );
    }
}

#[gpui_kit::test]
async fn offline_stream_preserves_only_protocol_across_restart(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            let slot = w.files.get_mut(&w.active).unwrap();
            slot.title = Some("private-name".into());
            slot.resume = Some(Resume::Stream {
                protocol: "Serial".into(),
                device: Some("private-device".into()),
                missing: true,
            });
            let named = serde_json::to_string(&w.capture_layout(true, cx)).unwrap();
            assert!(named.contains("private-name") && named.contains("private-device"));
            let saved = w.snapshot(cx);
            assert!(!serde_json::to_string(&saved).unwrap().contains("private-"));
            w.install_layout(saved, false, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = owner.read(cx);
        let slot = &w.files[&w.active];
        assert!(slot.shell.is_none() && slot.attempt.is_none());
        assert!(matches!(
            &slot.resume,
            Some(Resume::Stream { protocol, device: None, missing: false }) if protocol == "Serial"
        ));
    });
}

#[gpui_kit::test]
async fn restored_local_badge_tracks_launch_and_returns_to_offline_on_failure(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            let id = w.active;
            w.files.get_mut(&id).unwrap().resume = Some(Resume::Local {
                program: "missing-test-shell".into(),
                folder: Some(temp.path().into()),
                emulation: Default::default(),
                missing: false,
            });
            assert!(
                w.tab_hint_text(id, cx)
                    .contains(&itinavis::label("snapshot.offline"))
            );
            w.restore_local_terminal(id, None, win, cx);
            assert!(
                w.tab_hint_text(id, cx)
                    .contains(&itinavis::label("ssh.connecting"))
            );
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = owner.read(cx);
        assert!(matches!(
            w.files[&w.active].resume,
            Some(Resume::Local { missing: true, .. })
        ));
        assert!(
            w.tab_hint_text(w.active, cx)
                .contains(&itinavis::label("snapshot.offline"))
        );
    });
}

#[gpui_kit::test]
async fn named_layout_can_reopen_an_empty_window(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (_, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::init_workspace(folder, true, true, win, cx))
            })
        })
        .await
        .unwrap();
    let path = temp.path().join("snapshots.json");
    let empty = cx.update(|cx| owner.read(cx).capture_layout(true, cx));
    store(&path, "empty".into(), vec![empty]).unwrap();
    let mut library = load(&path, &temp.path().join("no-catalog.json")).unwrap();
    let saved = library.remove("empty").unwrap();
    cx.update(|cx| owner.update(cx, |w, cx| w.restore_named(saved, cx)));
    cx.run_until_parked();
    cx.update(|cx| {
        owner.update(cx, |w, cx| {
            assert!(w.files.is_empty());
            let others = Workspace::other_workspaces(cx);
            assert_eq!(others.len(), 1);
            let restored = others[0].read(cx);
            assert!(restored.secondary_window);
            assert!(restored.groups.is_empty() && restored.files.is_empty());
        });
    });
}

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
                w.update_pane(cx, |p, cx| {
                    p.set_design(Some(FileDesign::Finder), cx);
                    p.set_layout(FileLayout::Gallery, cx);
                });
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
                slot.pane.update(cx, |p, cx| {
                    p.set_design(Some(FileDesign::Explorer), cx);
                    p.set_layout(FileLayout::LargeIcons, cx);
                });
                let snapshot = w.capture_layout(true, cx);
                assert_eq!(snapshot.groups[&0].selected, 1);
                let automatic = w.snapshot(cx);
                let group = &automatic.groups[&0];
                assert_eq!(group.tabs.len(), 2);
                assert_eq!(group.tabs[0].design, Some(FileDesign::Finder));
                assert_eq!(group.tabs[1].design, Some(FileDesign::Explorer));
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
        assert_eq!(w.files[&0].pane.read(cx).design(), FileDesign::Finder);
        assert_eq!(w.files[&0].pane.read(cx).layout(), FileLayout::Gallery);
        let slot = &w.files[&w.active];
        assert_eq!(slot.pane.read(cx).design(), FileDesign::Explorer);
        assert_eq!(slot.pane.read(cx).layout(), FileLayout::LargeIcons);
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
