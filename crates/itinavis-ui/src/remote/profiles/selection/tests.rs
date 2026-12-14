use super::{Catalog, Manager, Profile, Removal, Store, catalog};
use crate::{Workspace, bind_keys, remote::Live};
use gpui_kit::{AppContext, TestAppContext, component::WindowExt, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

fn three_profiles() -> Catalog {
    let mut data = Catalog::default();
    for id in 1..=3 {
        data.save_profile(Profile {
            id,
            name: format!("Server {id}"),
            group: String::new(),
            favorite: false,
            host: format!("server-{id}.test"),
            port: 22,
            user: "test".into(),
            private_key: String::new(),
            storage: None,
            agent: None,
            prefs: Default::default(),
        })
        .unwrap();
    }
    data.recent = vec![2, 3, 1];
    data
}

#[test]
fn confirmation_is_bound_to_the_profiles_and_selection_that_were_shown() {
    let mut data = three_profiles();
    let checked = [1, 2].into();
    let selection = Removal::new(&data, &checked, None).unwrap();
    assert!(Removal::new(&data, &Default::default(), None).is_none());
    assert!(Removal::new(&data, &[1, 99].into(), None).is_none());
    assert!(selection.apply(&data, &[1, 3].into()).is_err());
    let single = Removal::new(&data, &checked, Some(3)).unwrap();
    assert_eq!(single.apply(&data, &checked).unwrap().recent, [2, 1]);
    data.profiles[2].name = "Edited elsewhere".into();
    assert!(single.apply(&data, &checked).is_err());
    let after = selection.apply(&data, &checked).unwrap();
    assert_eq!(after.recent, [3]);
    assert_eq!(after.profiles, [data.profiles[2].clone()]);
    data.profiles[1].port = 2222;
    assert!(selection.apply(&data, &checked).is_err());
    data.remove(&[2].into());
    assert!(selection.apply(&data, &checked).is_err());
}

#[gpui_kit::test]
async fn bulk_removal_can_be_cancelled_and_keeps_connected_tabs_open(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let before = three_profiles();
    crate::settings::write_json(&path, &before).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let live = Live::for_test("Server 1", folder.clone());
    let (window, w) = cx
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
    let panel = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(path.clone()), cx);
            w.update(cx, |v, cx| {
                let panel = Manager::sidebar(v, Some(store), win, cx);
                v.servers = Some(panel.clone());
                v.server_view.visible = true;
                v.server_view.pinned = true;
                v.server_view.width = 16;
                v.files.get_mut(&v.active).unwrap().session = Some(live.clone());
                cx.notify();
                panel
            })
        })
        .unwrap();
    cx.run_until_parked();
    panel.update(cx, |m, cx| m.check(cx, |s| s.extend([1, 2])));
    cx.run_until_parked();
    let trigger = |cx: &mut TestAppContext, key: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match key {
                "menu" => win.right_click(("server", 1usize), cx),
                "up" | "enter" => win.press(key, cx),
                "cancel" | "ok" => {
                    assert!(win.find(("server-remove-item", 1usize)).visible());
                    assert!(win.find(("server-remove-item", 2usize)).visible());
                    assert!(win.try_find(("server-remove-item", 3usize)).is_none());
                    assert!(win.find("server-remove-live").visible());
                    win.click(key, cx);
                }
                _ => win.click(key, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    for key in ["menu", "up", "enter", "cancel"] {
        trigger(cx, key);
    }
    assert_eq!(catalog::load(&path).unwrap(), before);
    trigger(cx, "server-remove-checked");
    trigger(cx, "ok");
    let saved = catalog::load(&path).unwrap();
    assert_eq!(saved.profiles, [before.profiles[2].clone()]);
    assert_eq!(saved.recent, [3]);
    cx.update(|cx| {
        let v = w.read(cx);
        assert!(Arc::ptr_eq(
            v.files[&v.active].session.as_ref().unwrap(),
            &live
        ));
        assert!(panel.read(cx).store.read(cx).checked.is_empty());
    });
}

#[gpui_kit::test]
async fn manager_and_sidebar_share_marks_and_expansions_but_only_folders_reopen(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let tree = path.with_extension("tree.json");
    let mut data = three_profiles();
    data.ensure_group("Team/Operations").unwrap();
    data.profiles[0].group = "Team".into();
    data.profiles[1].group = "Team/Operations".into();
    crate::settings::write_json(&path, &data).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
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
    cx.simulate_window_resize(window, size(px(1260.), px(860.)));
    let create_sidebar = |cx: &mut TestAppContext| {
        let panel = cx
            .update_window(window, |_, win, cx| {
                let store = Store::open(Ok(path.clone()), cx);
                w.update(cx, |v, cx| {
                    let panel = Manager::sidebar(v, Some(store), win, cx);
                    v.servers = Some(panel.clone());
                    v.server_view.visible = true;
                    v.server_view.pinned = true;
                    v.server_view.width = 20;
                    cx.notify();
                    panel
                })
            })
            .unwrap();
        cx.run_until_parked();
        panel
    };
    let panel = create_sidebar(cx);
    let click = |cx: &mut TestAppContext, key: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("server", 1usize)).is_none());
        assert!(win.try_find(("server", 2usize)).is_none());
        assert_eq!(panel.read(cx).visible_servers(cx), [3]);
        win.click(("server", 3usize), cx);
        win.render_frame(cx);
        win.click(("check-server", 3usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let verify = |cx: &mut TestAppContext, expected: &[u64]| {
        cx.update(|cx| {
            let state = panel.read(cx);
            assert_eq!(state.selected, Some(3));
            assert_eq!(
                state.store.read(cx).checked,
                expected.iter().copied().collect()
            );
        })
    };
    verify(cx, &[3]);
    click(cx, "server-select-all");
    verify(cx, &[1, 2, 3]);
    click(cx, "server-clear-all");
    verify(cx, &[]);
    click(cx, "server-toggle-selection");
    verify(cx, &[1, 2, 3]);
    click(cx, "group-check-Team");
    verify(cx, &[3]);
    click(cx, "server-group-Team");
    cx.update(|cx| assert_eq!(panel.read(cx).visible_servers(cx), [1, 3]));
    click(cx, "server-group-Team/Operations");
    cx.update(|cx| assert_eq!(panel.read(cx).visible_servers(cx), [2, 1, 3]));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let x = win.find("group-check-Team").bounds().left();
        assert_eq!(x, win.find("group-check-Team/Operations").bounds().left());
        for id in 1usize..=3 {
            assert_eq!(x, win.find(("check-server", id)).bounds().left());
        }
    })
    .unwrap();
    let manager = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |v, cx| Manager::open(v, None, None, win, cx))
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(panel.read(cx).store, manager.read(cx).store);
        let dialog = win.within(("dialog-instance", 0usize));
        let x = dialog.find("group-check-Team").bounds().left();
        assert_eq!(
            x,
            dialog.find("group-check-Team/Operations").bounds().left()
        );
        for id in 1usize..=3 {
            assert_eq!(x, dialog.find(("check-server", id)).bounds().left());
        }
        // A shared tree cursor must not turn a blank draft into an edit of Server 3.
        assert_eq!(manager.read(cx).tree_cursor(cx), Some(3));
        assert_eq!(manager.read(cx).selected, None);
        assert!(manager.read(cx).host.read(cx).value().is_empty());
        win.within(("dialog-instance", 0usize))
            .click_with_modifiers(
                ("server", 2usize),
                gpui_kit::Modifiers {
                    shift: true,
                    ..Default::default()
                },
                cx,
            );
    })
    .unwrap();
    cx.run_until_parked();
    verify(cx, &[1, 2, 3]);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.within(("dialog-instance", 0usize))
            .click(("check-server", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    verify(cx, &[2, 3]);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.within(("dialog-instance", 0usize))
            .click(("server", 2usize), cx);
        win.render_frame(cx);
        win.within(("dialog-instance", 0usize))
            .click("server-group-Team/Operations", cx);
        win.close_dialog(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(panel.read(cx).selected, Some(2));
        assert_eq!(panel.read(cx).store.read(cx).checked, [2, 3].into());
        assert_eq!(panel.read(cx).visible_servers(cx), [1, 3]);
    });
    // A previous cursor in a closed group must not join a fresh Ctrl selection.
    click(cx, "server-clear-all");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click_with_modifiers(
            ("server", 1usize),
            gpui_kit::Modifiers {
                control: true,
                ..Default::default()
            },
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(panel.read(cx).store.read(cx).checked, [1].into()));
    assert_eq!(
        crate::settings::read_json::<Vec<String>>(&tree).unwrap(),
        ["Team"]
    );
    let reopened = create_sidebar(cx);
    cx.update(|cx| {
        assert_eq!(reopened.read(cx).visible_servers(cx), [1, 3]);
        assert!(reopened.read(cx).store.read(cx).checked.is_empty());
    });
    click(cx, "server-group-Team");
    assert!(
        crate::settings::read_json::<Vec<String>>(&tree)
            .unwrap()
            .is_empty()
    );
    let closed = create_sidebar(cx);
    cx.update(|cx| assert_eq!(closed.read(cx).visible_servers(cx), [3]));
    assert_eq!(catalog::load(&path).unwrap(), data);
}
