use super::*;
use gpui_kit::{Modifiers, MouseButton, point, test::TestEventExt};
use std::time::Duration;

#[gpui_kit::test]
async fn folder_properties_report_descendants_and_open_the_ssh_editor(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut data = three_profiles();
    data.ensure_group("Lab/Sub").unwrap();
    data.ensure_group("Laboratory").unwrap();
    for (profile, group) in data
        .profiles
        .iter_mut()
        .zip(["Lab", "Lab/Sub", "Laboratory"])
    {
        profile.group = group.into();
    }
    catalog::save(&path, &Catalog::default(), data).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-group-Lab", cx);
        win.press("alt-enter", cx);
        win.render_frame(cx);
        assert_eq!(win.find("folder-location").label(), Some("Lab"));
        assert_eq!(win.find("server.folder.subfolders").label(), Some("1"));
        assert_eq!(win.find("server.folder.total").label(), Some("2"));
        assert_eq!(win.find("server.folder.ssh").label(), Some("2"));
        assert!(win.try_find("server-group-name").is_none());
        win.click("folder-edit", cx);
        win.render_frame(cx);
        assert!(win.try_find("folder-location").is_none());
        assert!(win.has_active_dialog(cx));
        assert!(panel.read(cx).store.read(cx).checked.is_empty());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn alt_i_and_alt_y_reopen_and_select_the_correct_filter(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    catalog::save(&path, &Catalog::default(), three_profiles()).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let owner = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| w.toggle_servers(win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    for (key, field, value) in [
        ("alt-i", "server-search", "first"),
        ("alt-y", "snippet.search", "cmd"),
        ("alt-i", "server-search", "second"),
        ("alt-y", "snippet.search", "other"),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.input(value, cx);
            win.render_frame(cx);
            assert_eq!(win.find(field).value(), Some(value), "{key}");
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn server_shortcuts_follow_marks_instead_of_the_previous_cursor(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut data = three_profiles();
    data.ensure_group("Lab").unwrap();
    data.profiles[0].group = "Lab".into();
    catalog::save(&path, &Catalog::default(), data).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let owner = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    owner.update(cx, |w, _| w.connecting = true);
    let ctrl = Modifiers {
        control: true,
        ..Default::default()
    };
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-group-Lab", cx);
        win.click_with_modifiers(("server", 2usize), ctrl, cx);
        win.press("ctrl-alt-s", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            owner
                .read(cx)
                .server_queue
                .iter()
                .map(|r| r.original.id)
                .collect::<Vec<_>>(),
            [2]
        )
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("server", 3usize), cx);
        win.click_with_modifiers(("server", 2usize), ctrl, cx);
        win.press("ctrl-d", cx);
        win.render_frame(cx);
        assert!(win.try_find("duplicate-name").is_none());
        win.click_with_modifiers(("server", 3usize), ctrl, cx);
        win.press("ctrl-d", cx);
        win.render_frame(cx);
        assert_eq!(win.find("duplicate-name").value(), Some("Server 2 (1)"));
        win.click("cancel", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-manage", cx);
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let entry = menu.find_by_label(&itinavis::label("server.actions.profiles"));
        menu.hover(entry.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(Duration::from_millis(330));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut menu = win.within("submenu");
        let entry = menu.find_by_label(&itinavis::label("server.actions.duplicate"));
        menu.click(entry.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("duplicate-name").value(), Some("Server 2 (1)"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn cutting_marked_folders_keeps_their_children_and_empty_folders(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut data = three_profiles();
    for g in ["Lab/Team/Empty", "Blank", "Other"] {
        data.ensure_group(g).unwrap();
    }
    data.profiles[0].group = "Lab/Team".into();
    catalog::save(&path, &Catalog::default(), data).unwrap();
    let (window, _panel) = open_sidebar(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        win.render_frame(cx);
        win.click_with_modifiers("server-group-Lab", ctrl, cx);
        win.click_with_modifiers("server-group-Blank", ctrl, cx);
        win.press("ctrl-x", cx);
        win.click("server-group-Other", cx);
        win.press("ctrl-v", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let data = catalog::load(&path).unwrap();
    assert!(data.groups.iter().any(|g| g == "Other/Lab/Team/Empty"));
    assert!(data.groups.iter().any(|g| g == "Other/Blank"));
    assert_eq!(data.profile(1).unwrap().group, "Other/Lab/Team");
    assert_eq!(data.profile(2).unwrap().group, "");
}

#[gpui_kit::test]
async fn folder_clipboard_preserves_empty_children_and_renames_only_the_copy(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let mut data = three_profiles();
    data.ensure_group("Lab/Team/Empty").unwrap();
    data.ensure_group("Other").unwrap();
    data.profiles[0].group = "Lab/Team".into();
    catalog::save(&path, &Catalog::default(), data).unwrap();
    let (window, _panel) = open_sidebar(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-group-Lab", cx);
        win.click("server-group-Lab/Team", cx);
        win.press("ctrl-shift-c", cx);
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("Lab/Team")
        );
        win.press("ctrl-c", cx);
        win.click("server-group-Other", cx);
        win.press("ctrl-v", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let copied = catalog::load(&path).unwrap();
    assert!(copied.groups.iter().any(|g| g == "Other/Team/Empty"));
    assert_eq!(copied.profiles.len(), 4);
    assert_ne!(copied.profiles[3].id, 1);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-group-Other/Team", cx);
        win.press("f2", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("server-rename").is_some());
        win.input("Backup", cx);
        assert_eq!(win.find("server-rename").value(), Some("Backup"));
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let renamed = catalog::load(&path).unwrap();
    assert!(renamed.groups.iter().any(|g| g == "Other/Backup/Empty"));
    assert_eq!(renamed.profiles[3].group, "Other/Backup");
    assert_eq!(renamed.profile(1).unwrap().group, "Lab/Team");
}

#[gpui_kit::test]
async fn folder_connect_queues_only_available_descendants(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let mut data = three_profiles();
    data.ensure_group("Lab/Team").unwrap();
    data.profiles[0].group = "Lab/Team".into();
    data.profiles[1].group = "Lab".into();
    catalog::save(&path, &Catalog::default(), data).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let owner = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    owner.update(cx, |w, _| w.connecting = true);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.right_click("server-group-Lab", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let entry = menu.find_by_label(&itinavis::label("server.actions.tabs"));
        menu.click(entry.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            owner
                .read(cx)
                .server_queue
                .iter()
                .map(|r| r.original.id)
                .collect::<Vec<_>>(),
            [1, 2]
        )
    });
}

#[gpui_kit::test]
async fn duplicate_selects_the_first_free_name_and_keeps_the_original(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let mut before = three_profiles();
    before.profiles[0].favorite = true;
    before.profiles[0].prefs.description = Some("Deployment".into());
    before.profiles[0].prefs.keepalive_secs = Some(55);
    before.profiles[1].name = "server 1 (1)".into();
    catalog::save(&path, &Catalog::default(), before.clone()).unwrap();
    let (window, _panel) = open_sidebar(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("server", 1usize), cx);
        win.press("ctrl-d", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("duplicate-name").is_some());
        assert_eq!(win.find("duplicate-name").value(), Some("Server 1 (2)"));
        win.input("Clone", cx);
        for (id, value) in [
            ("duplicate-address", "clone.test"),
            ("duplicate-port", "2222"),
        ] {
            win.click(id, cx);
            win.press("ctrl-a", cx);
            win.input(value, cx);
        }
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let after = catalog::load(&path).unwrap();
    assert_eq!(&after.profiles[..3], &before.profiles);
    let mut expected = before.profiles[0].clone();
    assert_eq!(after.profiles.len(), 4);
    expected.id = after.profiles[3].id;
    expected.name = "Clone".into();
    expected.host = "clone.test".into();
    expected.port = 2222;
    assert_eq!(after.profiles[3], expected);
}

#[gpui_kit::test]
async fn find_uses_independent_fields_reveals_closed_groups_and_wraps(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let mut data = three_profiles();
    data.ensure_group("Team/Production").unwrap();
    data.profiles[0].group = "Team/Production".into();
    data.profiles[0].prefs.description = Some("Deploy on Server".into());
    data.profiles[1].prefs.description = Some("server".into());
    data.profiles[2].prefs.description = Some("Server".into());
    catalog::save(&path, &Catalog::default(), data).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("server", 2usize), cx);
        win.click("server-search", cx);
        win.input("server-2.test", cx);
        win.press("ctrl-f", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("server-find").is_some());
        assert_eq!(win.find("server-find").value(), Some("server-2.test"));
        win.input("Server", cx);
        for id in [
            "server.find.name",
            "server.find.host",
            "server.find.folder",
            "server.find.case",
        ] {
            win.click(id, cx);
        }
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for id in [3, 1, 3] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(panel.read(cx).tree_cursor(cx), Some(id));
            assert!(win.find(("server", id as usize)).visible());
            win.press("f3", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn rename_distinguishes_selection_edit_cancel_and_activation(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    catalog::save(&path, &Catalog::default(), three_profiles()).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let owner = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    owner.update(cx, |w, _| w.connecting = true);
    let wait = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(Duration::from_millis(650));
        cx.run_until_parked();
    };
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("server-name", 1usize), cx);
    })
    .unwrap();
    wait(cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("server-rename").is_none());
        win.click(("server-name", 1usize), cx);
    })
    .unwrap();
    wait(cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("server-rename").is_some());
        win.input("Canceled", cx);
        assert_eq!(win.find("server-rename").value(), Some("Canceled"));
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("server-rename").is_none());
        assert_eq!(
            panel.read(cx).store.read(cx).data.profile(1).unwrap().name,
            "Server 1"
        );
        win.click(("server", 2usize), cx);
        win.press("f2", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("server-rename").is_some());
        win.input("Renamed", cx);
        assert_eq!(win.find("server-rename").value(), Some("Renamed"));
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        catalog::load(&path).unwrap().profile(2).unwrap().name,
        "Renamed"
    );
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.double_click(("server-name", 2usize), cx);
    })
    .unwrap();
    wait(cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("server-rename").is_none());
        assert_eq!(owner.read(cx).server_queue.len(), 1);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn context_rename_targets_the_clicked_row_and_hands_focus_to_the_editor(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let mut before = three_profiles();
    before.ensure_group("Lab").unwrap();
    catalog::save(&path, &Catalog::default(), before).unwrap();
    let (window, _panel) = open_sidebar(cx, &path).await;
    for (row, value) in [
        (gpui_kit::ElementId::from(("server", 1usize)), "First"),
        ("server-group-Lab".into(), "Development"),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(("server", 3usize), cx);
            win.right_click(row, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let mut menu = win.within("popup-menu");
            let entry = menu.find_by_label(&itinavis::label("common.rename"));
            menu.click(entry.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("server-rename").is_some());
            win.input(value, cx);
            assert_eq!(win.find("server-rename").value(), Some(value));
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    let after = catalog::load(&path).unwrap();
    assert_eq!(after.groups, ["Development"]);
    assert_eq!(after.profile(1).unwrap().name, "First");
    assert_eq!(after.profile(3).unwrap().name, "Server 3");
}

#[gpui_kit::test]
async fn drag_with_modifiers_moves_the_branch_and_preserves_manual_order(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let mut data = three_profiles();
    data.ensure_group("Lab/Team").unwrap();
    data.ensure_group("Other").unwrap();
    data.profiles[0].group = "Lab/Team".into();
    catalog::save(&path, &Catalog::default(), data).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let drag = |cx: &mut TestAppContext,
                source: gpui_kit::ElementId,
                target: gpui_kit::ElementId,
                inside: bool,
                allowed: bool| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let start = win.find(source).bounds().center();
            let bounds = win.find(target).bounds();
            let end = if inside {
                bounds.center()
            } else {
                point(bounds.center().x, bounds.top() + px(1.))
            };
            win.change_modifiers(
                Modifiers {
                    control: true,
                    shift: true,
                    alt: true,
                    ..Default::default()
                },
                cx,
            );
            win.pointer_down(start, MouseButton::Left, cx);
            win.pointer_move(start + point(px(10.), px(0.)), Some(MouseButton::Left), cx);
            win.pointer_move(end, Some(MouseButton::Left), cx);
            assert!(cx.has_active_drag());
            assert_eq!(win.try_find("server-drop-target").is_some(), allowed);
            if allowed {
                let marker = win.find("server-drop-target").bounds();
                assert_eq!(marker.size.height >= bounds.size.height * 0.5, inside);
            }
            win.pointer_up(end, MouseButton::Left, cx);
            assert!(win.try_find("server-drop-target").is_none());
            win.change_modifiers(Modifiers::default(), cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    drag(
        cx,
        "server-group-Lab".into(),
        "server-group-Other".into(),
        true,
        true,
    );
    assert_eq!(
        catalog::load(&path).unwrap().profile(1).unwrap().group,
        "Other/Lab/Team"
    );
    drag(
        cx,
        "server-group-Other".into(),
        "server-group-Other/Lab".into(),
        true,
        false,
    );
    assert_eq!(
        catalog::load(&path).unwrap().profile(1).unwrap().group,
        "Other/Lab/Team"
    );
    drag(
        cx,
        ("server", 3usize).into(),
        ("server", 2usize).into(),
        false,
        true,
    );
    cx.update(|cx| assert_eq!(panel.read(cx).visible_servers(cx), [3, 2]));
    let reopened = cx.update(|cx| Store::open(Ok(path.clone()), cx));
    cx.run_until_parked();
    cx.update(|cx| {
        let s = reopened.read(cx);
        assert!(s.manual[&Target::Profile(3)] < s.manual[&Target::Profile(2)]);
    });
    for key in ["server.catalog.reset_order", "server.catalog.manual"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("server.catalog.sort", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let mut menu = win.within("popup-menu");
            let action = menu.find_by_label(&itinavis::label(key));
            menu.click(action.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(panel.read(cx).visible_servers(cx), [2, 3]));
    }
}
