use super::{Catalog, Manager, Profile, Removal, Store, Target, catalog};
use crate::{Workspace, bind_keys, remote::Live};
use gpui_kit::{AppContext, TestAppContext, component::WindowExt, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;
mod drop;
mod manager;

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
    let groups = Default::default();
    let selection = Removal::new(&data, &checked, &groups, Target::Selection).unwrap();
    assert!(Removal::new(&data, &Default::default(), &groups, Target::Selection).is_none());
    assert!(Removal::new(&data, &[1, 99].into(), &groups, Target::Selection).is_none());
    assert!(selection.apply(&data, &[1, 3].into(), &groups).is_err());
    let single = Removal::new(&data, &checked, &groups, Target::Profile(3)).unwrap();
    assert_eq!(
        single.apply(&data, &checked, &groups).unwrap().recent,
        [2, 1]
    );
    data.profiles[2].name = "Edited elsewhere".into();
    assert!(single.apply(&data, &checked, &groups).is_err());
    let after = selection.apply(&data, &checked, &groups).unwrap();
    assert_eq!(after.recent, [3]);
    assert_eq!(after.profiles, [data.profiles[2].clone()]);
    data.profiles[1].port = 2222;
    assert!(selection.apply(&data, &checked, &groups).is_err());
    data.remove(&[2].into());
    assert!(selection.apply(&data, &checked, &groups).is_err());
}

#[test]
fn deleting_a_branch_keeps_similar_prefixes_and_rejects_late_arrivals() {
    let mut data = three_profiles();
    data.ensure_group("A/Empty").unwrap();
    data.ensure_group("AB").unwrap();
    data.profiles[0].group = "A".into();
    data.profiles[1].group = "AB".into();
    let ids = Default::default();
    let groups = Default::default();
    let branch = Removal::new(&data, &ids, &groups, Target::Group("A".into())).unwrap();
    let after = branch.apply(&data, &ids, &groups).unwrap();
    assert_eq!(after.groups, ["AB"]);
    assert_eq!(after.recent, [2, 3]);
    assert_eq!(after.profiles, data.profiles[1..]);
    let all = Removal::new(&data, &ids, &groups, Target::All).unwrap();
    let after = all.apply(&data, &ids, &groups).unwrap();
    assert!(after.groups.is_empty() && after.profiles.is_empty() && after.recent.is_empty());
    assert_eq!(after.defaults, data.defaults);
    let groups = ["A/Empty".to_owned()].into();
    let checked = Removal::new(&data, &ids, &groups, Target::Selection).unwrap();
    data.ensure_group("A/Empty/New").unwrap();
    assert!(checked.apply(&data, &ids, &groups).is_err());
    assert!(branch.apply(&data, &ids, &groups).is_err());
    assert!(all.apply(&data, &ids, &groups).is_err());
}

#[test]
fn partial_selection_never_removes_an_ancestor_of_an_unchecked_entry() {
    let mut data = three_profiles();
    data.ensure_group("A/Nested/Empty").unwrap();
    data.ensure_group("B").unwrap();
    data.profiles[1].group = "A/Nested".into();
    let mut groups = data.groups.iter().cloned().collect();
    data.retain_complete_groups(&[1, 3].into(), &mut groups);
    assert_eq!(groups, ["A/Nested/Empty".to_owned(), "B".to_owned()].into());
    let mut groups = ["A".to_owned(), "A/Nested".to_owned()].into();
    data.retain_complete_groups(&[1, 2, 3].into(), &mut groups);
    assert!(groups.is_empty());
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
    let trash_bounds = |cx: &mut TestAppContext, count: usize| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(panel.read(cx).store.read(cx).checked.len(), count);
            assert_eq!(win.find_all("server-remove-current").len(), 1);
            assert!(win.try_find("server-remove-checked").is_none());
            let trash = win.find("server-remove-current");
            assert!(trash.visible());
            assert!(trash.bounds().bottom() <= win.find("ssh-profiles").bounds().top());
            trash.bounds()
        })
        .unwrap()
    };
    let initial = trash_bounds(cx, 0);
    let trigger = |cx: &mut TestAppContext, key: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match key {
                "first" => win.click(("check-server", 1usize), cx),
                "second" => win.click(("check-server", 2usize), cx),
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
    for (key, count) in [
        ("server-check-mode", 0),
        ("first", 1),
        ("server-select-all", 3),
        ("server-clear-selection", 0),
        ("first", 1),
        ("second", 2),
    ] {
        trigger(cx, key);
        assert_eq!(trash_bounds(cx, count), initial, "{key}");
    }
    for key in ["menu", "up", "enter", "cancel"] {
        trigger(cx, key);
    }
    assert_eq!(catalog::load(&path).unwrap(), before);
    trigger(cx, "server-remove-current");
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

async fn open_sidebar(
    cx: &mut TestAppContext,
    path: &std::path::Path,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Manager>) {
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: path.parent().unwrap().into(),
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
    let panel = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(path.to_owned()), cx);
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
    (window, panel)
}

#[gpui_kit::test]
async fn quick_connect_split_buttons_open_host_and_share_both_choices(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    catalog::save(&path, &Catalog::default(), three_profiles()).unwrap();
    let (window, _panel) = open_sidebar(cx, &path).await;
    for (main, arrow) in [
        ("quick-connect", "quick-connect-options"),
        ("server-quick", "server-quick-options"),
    ] {
        for choice in [None, Some("Alt+Q"), Some("Alt+Shift+Q")] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let a = win.find(main).bounds();
                let b = win.find(arrow).bounds();
                assert!(a.right() <= b.left());
                if main == "quick-connect" {
                    assert!(b.right() <= win.find("search.files").bounds().left());
                }
                match choice {
                    Some("Alt+Q") => win.right_click(main, cx),
                    Some(_) => win.click(arrow, cx),
                    None => win.click(main, cx),
                }
            })
            .unwrap();
            cx.run_until_parked();
            if let Some(key) = choice {
                cx.update_window(window, |_, win, cx| {
                    win.render_frame(cx);
                    assert!(win.try_find("popup-menu").is_some(), "{main} {key}");
                    let mut menu = win.within("popup-menu");
                    assert!(menu.find("shortcut-Alt+Shift+Q").visible());
                    assert!(menu.find("shortcut-Alt+Q").visible());
                    menu.click(format!("shortcut-{key}"), cx);
                })
                .unwrap();
                cx.run_until_parked();
            }
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.try_find("popup-menu").is_none());
                let full = choice == Some("Alt+Shift+Q");
                assert_eq!(
                    win.try_find("enter-host-dialog").is_some(),
                    !full,
                    "{main} {choice:?}"
                );
                assert_eq!(win.try_find("quick-protocol").is_some(), full);
                win.press("escape", cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
    }
}

#[gpui_kit::test]
async fn delete_and_trash_confirm_the_same_marks_after_deselecting_the_focused_server(
    cx: &mut TestAppContext,
) {
    use gpui_kit::Modifiers;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    catalog::save(&path, &Catalog::default(), three_profiles()).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("server", 1usize), cx);
        win.click_with_modifiers(
            ("server", 3usize),
            Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
        win.click_with_modifiers(
            ("server", 2usize),
            Modifiers {
                control: true,
                ..Default::default()
            },
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    for key in ["delete", "trash"] {
        cx.update_window(window, |_, win, cx| {
            assert_eq!(panel.read(cx).store.read(cx).checked, [1, 3].into());
            win.render_frame(cx);
            if key == "delete" {
                win.press("delete", cx);
            } else {
                win.click("server-remove-current", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let targets = (1..=3usize)
                .filter(|i| win.try_find(("server-remove-item", *i)).is_some())
                .collect::<Vec<_>>();
            assert_eq!(targets, [1, 3], "{key}");
            win.click("cancel", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert_eq!(catalog::load(&path).unwrap().profiles.len(), 3);
}

#[gpui_kit::test]
async fn shift_selects_group_range_without_expanding_the_endpoint(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut before = three_profiles();
    for path in ["A", "B", "B/Nested", "C", "D"] {
        before.ensure_group(path).unwrap();
    }
    before.profiles[0].group = "B/Nested".into();
    before.profiles[1].group = "D".into();
    let before = catalog::save(&path, &Catalog::default(), before).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-group-A", cx);
        win.click_with_modifiers(
            "server-group-C",
            gpui_kit::Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
        let store = panel.read(cx).store.read(cx);
        assert_eq!(
            store.checked_groups,
            ["A", "B", "B/Nested", "C"].map(String::from).into()
        );
        assert_eq!(store.checked, [1].into());
        assert!(!store.expanded.contains("C"));
        win.press("delete", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("server-remove-group-B/Nested").visible());
        assert!(win.try_find("server-remove-group-D").is_none());
        assert!(win.try_find(("server-remove-item", 2usize)).is_none());
        win.click("cancel", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(catalog::load(&path).unwrap(), before);
}

#[gpui_kit::test]
async fn filtered_branches_collapse_independently_in_both_themes(cx: &mut TestAppContext) {
    use gpui_kit::component::{Theme, ThemeMode};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut before = three_profiles();
    for (i, name) in ["Team/A", "Team/B"].iter().enumerate() {
        before.ensure_group(name).unwrap();
        before.profiles[i].group = name.to_string();
        before.profiles[i].name = "Build".into();
    }
    catalog::save(&path, &Catalog::default(), before).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let owner = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    owner.update(cx, |w, cx| {
        w.server_view.width = 14;
        cx.notify();
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-check-mode", cx);
        win.render_frame(cx);
        assert_eq!(
            win.find("server-check-mode").bounds().center().y,
            win.find("server.catalog.sort").bounds().center().y
        );
        let master = win.find("server-toggle-selection").bounds();
        let select = win.find("server-select-all").bounds();
        let clear_button = win.find("server-clear-selection");
        assert_eq!(
            clear_button.label(),
            Some(itinavis::label("common.clear_all").as_str())
        );
        let clear = clear_button.bounds();
        let trash = win.find("server-remove-current").bounds();
        assert!(
            (master.center().y - select.center().y).abs() <= px(1.),
            "{master:?} {select:?} {clear:?} {trash:?}"
        );
        assert!(master.right() <= select.left());
        assert_eq!(select.right(), clear.left());
        let quick = win.find("server-quick").bounds();
        let duplicate = win.find("server-duplicate").bounds();
        assert!(clear.right() <= quick.left() || clear.bottom() <= quick.top());
        assert!(quick.right() <= duplicate.left());
        assert!((quick.center().y - trash.center().y).abs() <= px(1.));
        assert!((duplicate.center().y - trash.center().y).abs() <= px(1.));
        assert!(trash.right() <= win.find("server-list").bounds().right());
        let row_top = win.find("server-group-Team").bounds().top();
        assert_eq!(win.find("server-open-ssh").disabled(), Some(true));
        win.click("server-select-all", cx);
        win.render_frame(cx);
        assert_eq!(win.find("server-group-Team").bounds().top(), row_top);
        assert_eq!(panel.read(cx).store.read(cx).checked.len(), 3);
        let count = win.find("server-selection-count").bounds();
        let panel_bounds = win.find("server-list").bounds();
        for id in ["server-open-ssh", "server-open-many", "server-open-files"] {
            let action = win.find(id).bounds();
            assert!((action.center().y - count.center().y).abs() <= px(1.));
            assert!(action.right() <= panel_bounds.right());
        }
        let edit = win.find("server-batch").bounds();
        assert!(duplicate.right() <= edit.left() && edit.right() <= trash.left());
        assert!((edit.center().y - trash.center().y).abs() <= px(1.));
        assert!(trash.bottom() <= count.top());
        win.click("server-clear-selection", cx);
        win.render_frame(cx);
        assert!(panel.read(cx).store.read(cx).checked.is_empty());
    })
    .unwrap();
    for theme in [ThemeMode::Light, ThemeMode::Dark] {
        cx.update_window(window, |_, win, cx| {
            Theme::change(theme, Some(win), cx);
            win.render_frame(cx);
            win.click("server-search", cx);
            win.input("Build", cx);
            win.render_frame(cx);
            assert_eq!(panel.read(cx).visible_servers(cx), [1, 2]);
            let name = win.find(("server-name", 2usize)).bounds();
            assert!(name.size.width >= win.rem_size() * 2.);
            assert!(name.right() <= win.find(("server-ssh", 2usize)).bounds().left());
            win.click("server-group-Team/A", cx);
            win.render_frame(cx);
            assert_eq!(panel.read(cx).visible_servers(cx), [2]);
            assert!(win.try_find(("server", 1usize)).is_none());
            assert!(win.find(("server", 2usize)).visible());
            panel
                .read(cx)
                .search
                .clone()
                .update(cx, |field, cx| field.set_value("", win, cx));
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn right_drag_selects_until_release_and_routes_ordered_tabs(cx: &mut TestAppContext) {
    use super::{Destination, Mode, SplitAxis};
    use gpui_kit::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut before = three_profiles();
    before.profiles.swap(0, 2);
    catalog::save(&path, &Catalog::default(), before).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let owner = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    owner.update(cx, |w, _| w.connecting = true);
    let button = MouseButton::Right;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let position = win.find(("server", 3usize)).bounds().center();
        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("popup-menu").is_none());
        let position = win.find(("server", 1usize)).bounds().center();
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                pressed_button: Some(button),
                position,
                ..Default::default()
            }),
            cx,
        );
        win.render_frame(cx);
        assert_eq!(panel.read(cx).store.read(cx).checked, [1, 2, 3].into());
        assert!(win.try_find("popup-menu").is_none());
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    for (i, key) in [
        "server.actions.tabs",
        "server.actions.sftp",
        "server.actions.group",
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.right_click(("server", 2usize), cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find_all("popup-menu").len(), 1);
            let mut menu = win.within("popup-menu");
            let entry = menu.find_by_label(&itinavis::label(key));
            menu.click(entry.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        owner.update(cx, |w, _| {
            let requests = w.server_queue.drain(..).collect::<Vec<_>>();
            assert_eq!(
                requests.iter().map(|r| r.original.id).collect::<Vec<_>>(),
                [3, 2, 1]
            );
            for (j, r) in requests.iter().enumerate() {
                assert_eq!(
                    r.prefs.mode,
                    Some(if i == 1 { Mode::Files } else { Mode::Terminal })
                );
                assert_eq!(r.follow_previous, j > 0);
                assert!(
                    r.target
                        == if i == 2 && j == 0 {
                            Destination::Split(SplitAxis::Columns)
                        } else {
                            Destination::Tab
                        }
                );
            }
        });
    }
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
        win.render_frame(cx);
        win.right_click(("server", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(panel.read(cx).store.read(cx).checked, [2, 3].into());
        let mut menu = win.within("popup-menu");
        let item = menu.find_by_label(&itinavis::label("server.open.ssh"));
        menu.click(item.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let queue = &owner.read(cx).server_queue;
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].original.id, 1);
        assert_eq!(panel.read(cx).store.read(cx).checked, [2, 3].into());
    });
}

#[gpui_kit::test]
async fn context_launch_creates_one_window_or_one_neighbor_for_the_selection(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| cx.set_global(crate::remote::attempt::PendingHandshake::default()));
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    catalog::save(&path, &Catalog::default(), three_profiles()).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let owner = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    for key in ["server.actions.window", "server.actions.group"] {
        let groups = cx.update(|cx| owner.read(cx).groups.len());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            panel.update(cx, |m, cx| m.check(cx, |set| *set = [1, 3].into()));
            win.render_frame(cx);
            win.right_click(("server", 3usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let mut menu = win.within("popup-menu");
            let entry = menu.find_by_label(&itinavis::label(key));
            menu.click(entry.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let other: Vec<_> = Workspace::workspaces(cx).filter(|w| w != &owner).collect();
            assert_eq!(other.len(), 1);
            let split = key == "server.actions.group";
            assert_eq!(owner.read(cx).groups.len(), groups + usize::from(split));
            let w = if split {
                owner.read(cx)
            } else {
                other[0].read(cx)
            };
            let tabs: Vec<_> = w.groups[&w.group(w.active)]
                .tabs
                .iter()
                .filter_map(|id| w.files[id].attempt.as_ref()?.read(cx).profile())
                .collect();
            assert_eq!(tabs, [1, 3]);
        });
    }
}

#[gpui_kit::test]
async fn server_menu_exports_the_dragged_range_and_respects_shortcut_support(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{MouseButton, test::TestEventExt};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    catalog::save(&path, &Catalog::default(), three_profiles()).unwrap();
    let (window, _) = open_sidebar(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let start = win.find(("server", 2usize)).bounds().center();
        let end = win.find(("server", 3usize)).bounds().center();
        win.pointer_down(start, MouseButton::Right, cx);
        win.pointer_move(end, Some(MouseButton::Right), cx);
        assert!(win.try_find("popup-menu").is_none());
        win.pointer_up(end, MouseButton::Right, cx);
    })
    .unwrap();
    cx.run_until_parked();
    for (scope, key) in [
        ("popup-menu", "server.actions.profiles"),
        ("submenu", "server.actions.export"),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let mut menu = win.within(scope);
            if scope == "submenu" {
                assert_eq!(
                    menu.try_find_by_label(&itinavis::label("server.actions.shortcuts"))
                        .is_some(),
                    Manager::desktop_shortcuts_supported()
                );
            }
            let entry = menu.find_by_label(&itinavis::label(key));
            menu.click(entry.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    let output = temp.path().join("servers.json");
    cx.simulate_new_path_selection(|_| Some(output.clone()));
    cx.run_until_parked();
    let backup: serde_json::Value = crate::settings::read_json(&output).unwrap();
    let profiles = backup["servers"]["profiles"].as_array().unwrap();
    assert_eq!(profiles.len(), 2);
    assert_eq!(profiles[0]["name"], "Server 2");
    assert_eq!(profiles[1]["name"], "Server 3");
}

#[gpui_kit::test]
async fn server_menu_copies_and_moves_only_the_marked_profiles(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut before = three_profiles();
    before.ensure_group("Team").unwrap();
    catalog::save(&path, &Catalog::default(), before).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let click = |cx: &mut TestAppContext, key: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match key {
                "open" => win.right_click(("server", 1usize), cx),
                "folder" => win.right_click("server-group-Team", cx),
                _ => {
                    let mut menu = win.within(
                        if matches!(key, "server.actions.cut" | "server.actions.copy") {
                            "submenu"
                        } else {
                            "popup-menu"
                        },
                    );
                    let entry = menu.find_by_label(&itinavis::label(key));
                    menu.click(entry.path().last().unwrap().clone(), cx);
                }
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    for key in ["server.actions.copy", "server.actions.cut"] {
        panel.update(cx, |m, cx| m.check(cx, |set| *set = [1, 3].into()));
        cx.run_until_parked();
        for step in [
            "open",
            "server.actions.profiles",
            key,
            "folder",
            "server.actions.paste",
        ] {
            click(cx, step);
        }
        let after = catalog::load(&path).unwrap();
        assert_eq!(after.profiles.len(), 5);
        assert!(after.profile(2).unwrap().group.is_empty());
        for id in [1, 3] {
            let item = after.profile(id).unwrap();
            assert_eq!(item.group == "Team", key == "server.actions.cut");
            assert_eq!(item.name.ends_with(" (2)"), key == "server.actions.cut");
        }
    }
}

#[gpui_kit::test]
async fn server_menu_navigates_search_and_refreshes_the_tree(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let mut before = three_profiles();
    before.ensure_group("Team").unwrap();
    before.profiles[2].group = "Team".into();
    let saved = catalog::save(&path, &Catalog::default(), before).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let choose = |cx: &mut TestAppContext, key: &'static str| {
        for step in ["open", "server.actions.tree", key] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                if step == "open" {
                    win.right_click(("server", 1usize), cx);
                    return;
                }
                let mut menu = win.within(if step == key { "submenu" } else { "popup-menu" });
                let entry = menu.find_by_label(&itinavis::label(step));
                menu.click(entry.path().last().unwrap().clone(), cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
    };
    choose(cx, "server.actions.expand");
    cx.update(|cx| assert_eq!(panel.read(cx).visible_servers(cx), [3, 1, 2]));
    choose(cx, "server.actions.collapse");
    cx.update(|cx| assert_eq!(panel.read(cx).visible_servers(cx), [1, 2]));
    choose(cx, "server.catalog.logical");
    choose(cx, "server.show_transfers");
    let restored = cx.update(|cx| Store::open(Ok(path.clone()), cx));
    cx.run_until_parked();
    cx.update(|cx| {
        let store = restored.read(cx);
        assert_eq!(store.order, crate::sidebar_tree::TreeOrder::Logical);
        assert!(!store.show_transfers);
    });
    choose(cx, "server.catalog.by_name");
    choose(cx, "server.show_details");
    cx.update(|cx| {
        let store = panel.read(cx).store.read(cx);
        assert!(store.order == crate::sidebar_tree::TreeOrder::Alphabetic && store.show_details);
    });
    choose(cx, "server.actions.find");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.input("Server", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    // Opening the menu on Server 1 no longer moves the search cursor there.
    cx.update(|cx| assert_eq!(panel.read(cx).tree_cursor(cx), Some(3)));
    choose(cx, "server.actions.next");
    cx.update(|cx| assert_eq!(panel.read(cx).tree_cursor(cx), Some(1)));
    let mut edited = saved.clone();
    edited.profiles[0].name = "Edited".to_string();
    catalog::save(&path, &saved, edited).unwrap();
    choose(cx, "common.refresh");
    cx.update(|cx| {
        assert_eq!(
            panel.read(cx).store.read(cx).data.profile(1).unwrap().name,
            "Edited"
        )
    });
}

#[gpui_kit::test]
async fn reset_selected_appearance_preserves_unselected_profile_and_other_fields(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut before = three_profiles();
    let mut settings = crate::settings::Settings::default();
    let mut design = before.profiles[0].prefs.design(&settings);
    design.size = 31;
    settings
        .terminal_profiles
        .insert("Shared".into(), Some(design));
    for id in 1..=7 {
        let mut p = before.profiles[0].clone();
        p.id = id;
        p.name = format!("Build {id}");
        p.prefs.keepalive_secs = Some(33);
        p.prefs.font_size = (id <= 5).then_some(29);
        p.prefs.terminal_profile = (id >= 6).then(|| "Shared".into());
        p.prefs.foreground = (id <= 5).then_some(0x123456);
        before.save_profile(p).unwrap();
    }
    catalog::save(&path, &Catalog::default(), before).unwrap();
    let mut before = catalog::load(&path).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let owner = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    owner.update(cx, |w, _| w.settings = settings.clone());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("server", 1usize), cx);
        win.click_with_modifiers(
            ("server", 6usize),
            gpui_kit::Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
        win.render_frame(cx);
        win.right_click(("server", 2usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let entry = menu.find_by_label(&itinavis::label("server.actions.reset"));
        menu.click(entry.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let after = catalog::load(&path).unwrap();
    for p in &mut before.profiles[..6] {
        p.prefs.font_size = None;
        p.prefs.foreground = None;
        p.prefs.terminal_profile = None;
    }
    assert_eq!(before, after);
    cx.update(|cx| {
        assert_eq!(
            owner.read(cx).settings.terminal_profiles,
            settings.terminal_profiles
        )
    });
    for size in [14, 18] {
        settings.terminal_font_size = size;
        for server in &after.profiles {
            let prefs = server.connection_prefs(&after.defaults);
            assert_eq!(
                prefs.design(&settings).size,
                if server.id == 7 { 31 } else { size }
            );
        }
    }
}

#[gpui_kit::test]
async fn shift_stops_at_the_clicked_child_in_an_open_or_filtered_group(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut before = three_profiles();
    before.ensure_group("Team").unwrap();
    for p in &mut before.profiles {
        p.group = "Team".into();
    }
    catalog::save(&path, &Catalog::default(), before).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let shift = gpui_kit::Modifiers {
        shift: true,
        ..Default::default()
    };
    for step in 0..3 {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if step == 2 {
                win.click("server-search", cx);
                win.input("Team", cx);
                win.render_frame(cx);
                win.click("server-group-Team", cx);
                win.render_frame(cx);
                assert!(panel.read(cx).visible_servers(cx).is_empty());
            }
            if step == 1 {
                win.click(("server", 1usize), cx);
                win.click_with_modifiers("server-group-Team", shift, cx);
            } else {
                win.click("server-group-Team", cx);
                win.render_frame(cx);
                win.click_with_modifiers(("server", 1usize), shift, cx);
            }
            let store = panel.read(cx).store.read(cx);
            assert_eq!(store.checked, [1].into());
            assert!(store.checked_groups.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn hover_and_selection_paint_the_whole_server_row_without_underlining(
    cx: &mut TestAppContext,
) {
    use gpui_kit::component::ActiveTheme;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    catalog::save(&path, &Catalog::default(), three_profiles()).unwrap();
    let (window, _panel) = open_sidebar(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for state in 0..4 {
            match state {
                0 => win.hover(("server", 2usize), cx),
                1 => win.hover(("server-both", 2usize), cx),
                2 => win.click(("server", 2usize), cx),
                _ => win.click_with_modifiers(
                    ("server", 3usize),
                    gpui_kit::Modifiers {
                        control: true,
                        ..Default::default()
                    },
                    cx,
                ),
            }
            win.render_frame(cx);
            let color = if state < 2 {
                cx.theme().list_hover
            } else {
                cx.theme().list_active
            };
            for id in 2usize..=if state == 3 { 3 } else { 2 } {
                let name = win.find(("server", id)).bounds().scale(win.scale_factor());
                let button = win
                    .find(("server-both", id))
                    .bounds()
                    .scale(win.scale_factor());
                assert!(
                    win.painted_quads()
                        .iter()
                        .any(|q| q.background == color.into()
                            && q.bounds.contains(&name.center())
                            && q.bounds.contains(&button.center())),
                    "row {id}, state {state}"
                );
                assert!(
                    !win.painted_underlines()
                        .iter()
                        .any(|u| name.intersects(&u.bounds))
                );
            }
        }
    })
    .unwrap();
}

#[gpui_kit::test]
async fn floating_sidebar_follows_focus_without_stealing_it(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    catalog::save(&path, &Catalog::default(), three_profiles()).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let workspace = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    let step = |cx: &mut TestAppContext, action: &str, visible: bool| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match action {
                "focus command" => workspace.update(cx, |w, cx| w.focus_command(win, cx)),
                "select" => win.click(("server", 1usize), cx),
                "context menu" => win.right_click(("server", 1usize), cx),
                "escape" => win.press("escape", cx),
                "files" => win.click(("body", 0usize), cx),
                id => win.click(id.to_owned(), cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.try_find("server-list").is_some(), visible, "{action}");
            if action == "focus command" {
                assert_eq!(
                    win.find(workspace.read(cx).command_input_id(0usize))
                        .focused(),
                    Some(true)
                );
            }
            if matches!(action, "context menu" | "server-manage" | "escape") {
                assert_eq!(win.try_find("popup-menu").is_some(), action != "escape");
            }
        })
        .unwrap();
    };
    step(cx, "server-search", true);
    step(cx, "focus command", true);
    step(cx, "pin-servers", true);
    step(cx, "focus command", false);
    step(cx, "server-button", true);
    step(cx, "select", true);
    step(cx, "server-resize", true);
    step(cx, "server-search", true);
    step(cx, "context menu", true);
    step(cx, "escape", true);
    step(cx, "server-manage", true);
    step(cx, "escape", true);
    step(cx, "server-button", false);
    step(cx, "server-button", true);
    step(cx, "files", false);
    step(cx, "server-button", true);
    step(cx, "escape", false);
    step(cx, "server-button", true);
    step(cx, "server.groups.new", false);
    cx.update_window(window, |_, win, cx| {
        assert_eq!(win.find("server-group-name").focused(), Some(true));
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        assert!(workspace.read(cx).focus.is_focused(win));
    })
    .unwrap();
    step(cx, "server-button", true);
    gpui_kit::VisualTestContext::from_window(window, cx).deactivate_window();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!workspace.read(cx).servers_visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn sidebar_context_menu_belongs_to_the_list_and_yields_to_rows(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let (window, panel) = open_sidebar(cx, &path).await;
    for target in ["header", "empty", "background", "server", "group"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match target {
                "header" => win.right_click("server-heading", cx),
                "server" => win.right_click(("server", 1usize), cx),
                "group" => win.right_click("server-group-Team", cx),
                _ => win.right_click("ssh-profiles", cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if target == "header" {
                assert!(win.try_find("popup-menu").is_none());
                return;
            }
            assert_eq!(win.find_all("popup-menu").len(), 1, "{target}");
            let mut menu = win.within("popup-menu");
            let commands: &[&str] = match target {
                "server" => &["ssh.prompt.edit", "server.connection.double_click"],
                "group" => &["server.groups.rename"],
                _ => &[
                    "ssh.profile.new",
                    "server.groups.new",
                    "legacy.menu",
                    "server.connection.double_click",
                    "server.catalog.clear_catalog",
                ],
            };
            for key in commands {
                assert!(menu.find_by_label(&itinavis::label(key)).visible(), "{key}");
            }
            if target == "empty" {
                let action = menu.find_by_label(&itinavis::label("server.groups.new"));
                menu.click(action.path().last().unwrap().clone(), cx);
            } else {
                win.press("escape", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        if target == "empty" {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.click("server-group-name", cx);
                win.input("Team", cx);
                win.click("ok", cx);
            })
            .unwrap();
            cx.run_until_parked();
            assert_eq!(catalog::load(&path).unwrap().groups, ["Team"]);
            panel.update(cx, |m, cx| {
                m.store.update(cx, |s, cx| {
                    s.data.profiles = three_profiles().profiles;
                    cx.notify();
                });
            });
            cx.run_until_parked();
        }
    }
}

#[gpui_kit::test]
async fn sidebar_can_remove_empty_groups_and_review_the_full_catalogue(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut before = three_profiles();
    before.ensure_group("Empty/Nested").unwrap();
    before.ensure_group("Other").unwrap();
    before.ensure_group("Kept").unwrap();
    before.profiles[2].group = "Kept".into();
    before.profiles[2].storage = Some(crate::remote::Storage::Unavailable(
        serde_json::json!({"type": "future-provider"}),
    ));
    crate::settings::write_json(&path, &before).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let action = |cx: &mut TestAppContext, key: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match key {
                "context" => win.right_click("server-group-Other", cx),
                "up" | "enter" | "delete" => win.press(key, cx),
                "server.catalog.clear_catalog" => {
                    let mut menu = win.within("popup-menu");
                    let action = menu.find_by_label(&itinavis::label(key));
                    menu.click(action.path().last().unwrap().clone(), cx);
                }
                "selection" => {
                    assert!(win.find("server-remove-group-Empty").visible());
                    assert!(win.find("server-remove-group-Empty/Nested").visible());
                    assert!(win.find("server-remove-group-Other").visible());
                    assert!(win.try_find("server-remove-group-Kept").is_none());
                    assert!(win.try_find(("server-remove-item", 3usize)).is_none());
                }
                "all-eligible" => {
                    assert_eq!(win.find("server-select-all").disabled(), Some(true));
                    let state = panel.read(cx).store.read(cx);
                    assert_eq!(state.checked, [1, 2].into());
                    assert!(state.checked_groups.is_empty());
                }
                "filtered" => {
                    win.click("server-search", cx);
                    win.input("Server 1", cx);
                }
                "clear" => {
                    assert!(win.find("server-clear-scope").visible());
                    assert!(win.find("server-remove-group-Kept").visible());
                    assert!(win.find(("server-remove-item", 3usize)).visible());
                }
                _ => win.click(key, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    for key in [
        "context",
        "up",
        "enter",
        "cancel",
        "server-group-Other",
        "server-remove-current",
        "cancel",
        "server-check-mode",
        "group-check-Empty",
        "group-check-Other",
    ] {
        action(cx, key);
    }
    cx.update(|cx| {
        let store = panel.read(cx).store.read(cx);
        assert!(store.checked.is_empty());
        assert_eq!(store.checked_groups.len(), 3);
    });
    for key in ["delete", "selection", "cancel"] {
        action(cx, key);
    }
    assert_eq!(catalog::load(&path).unwrap(), before);
    for key in ["server-remove-current", "selection", "ok"] {
        action(cx, key);
    }
    let after = catalog::load(&path).unwrap();
    assert_eq!(after.groups, ["Kept"]);
    assert_eq!(after.profiles, before.profiles);
    for key in [
        "server-select-all",
        "all-eligible",
        "server-clear-selection",
        "filtered",
        "server-select-all",
    ] {
        action(cx, key);
    }
    cx.update(|cx| {
        let store = panel.read(cx).store.read(cx);
        assert_eq!(store.checked, [1].into());
        assert!(store.checked_groups.is_empty());
    });
    for key in [
        "server-manage",
        "server.catalog.clear_catalog",
        "clear",
        "cancel",
    ] {
        action(cx, key);
    }
    assert_eq!(catalog::load(&path).unwrap(), after);
    for key in [
        "server-manage",
        "server.catalog.clear_catalog",
        "clear",
        "ok",
    ] {
        action(cx, key);
    }
    let empty = catalog::load(&path).unwrap();
    assert!(empty.groups.is_empty() && empty.profiles.is_empty() && empty.recent.is_empty());
    cx.update(|cx| assert_eq!(panel.read(cx).store.read(cx).mark_count(), 0));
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
        assert!(win.try_find(("check-server", 3usize)).is_none());
        assert!(win.try_find(("server-caption", 3usize)).is_none());
        win.click("server-check-mode", cx);
        win.render_frame(cx);
        assert_eq!(win.find(("check-server", 3usize)).checked(), Some(true));
    })
    .unwrap();
    cx.run_until_parked();
    let verify = |cx: &mut TestAppContext, expected: &[u64]| {
        cx.update(|cx| {
            let state = panel.read(cx);
            if expected.is_empty() {
                assert_eq!(state.selected, None);
            }
            assert_eq!(
                state.store.read(cx).checked,
                expected.iter().copied().collect()
            );
        })
    };
    verify(cx, &[3]);
    click(cx, "server-select-all");
    verify(cx, &[1, 2, 3]);
    click(cx, "server-clear-selection");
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
        win.click(("server", 3usize), cx);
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
        assert_eq!(panel.read(cx).selected, None);
        assert_eq!(
            panel.read(cx).store.read(cx).group_cursor.as_deref(),
            Some("Team/Operations")
        );
        assert_eq!(panel.read(cx).store.read(cx).checked, [2].into());
        assert_eq!(panel.read(cx).visible_servers(cx), [1, 3]);
    });
    // A previous cursor in a closed group must not join a fresh Ctrl selection.
    click(cx, "server-clear-selection");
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
        crate::settings::read_json::<super::super::TreeState>(&tree)
            .unwrap()
            .expanded,
        ["Team".to_owned()].into()
    );
    let reopened = create_sidebar(cx);
    cx.update(|cx| {
        assert_eq!(reopened.read(cx).visible_servers(cx), [1, 3]);
        assert!(reopened.read(cx).store.read(cx).checked.is_empty());
    });
    click(cx, "server-group-Team");
    assert!(
        crate::settings::read_json::<super::super::TreeState>(&tree)
            .unwrap()
            .expanded
            .is_empty()
    );
    let closed = create_sidebar(cx);
    cx.update(|cx| assert_eq!(closed.read(cx).visible_servers(cx), [3]));
    assert_eq!(catalog::load(&path).unwrap(), data);
}

#[gpui_kit::test]
async fn double_click_opens_the_whole_selection_with_each_servers_own_mode(
    cx: &mut TestAppContext,
) {
    use super::Mode;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut data = three_profiles();
    data.profiles[0].prefs.double_click = Some(Mode::Terminal);
    data.profiles[1].prefs.double_click = Some(Mode::Files);
    data.profiles[0].name = "Zulu".into();
    data.profiles[1].name = "Alpha".into();
    data.profiles[2].name = "Zzz".into();
    catalog::save(&path, &Catalog::default(), data).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let owner = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    owner.update(cx, |w, _| w.connecting = true);
    for checks in [false, true] {
        panel.update(cx, |m, cx| {
            m.store.update(cx, |store, cx| {
                store.order = if checks {
                    crate::sidebar_tree::TreeOrder::Alphabetic
                } else {
                    crate::sidebar_tree::TreeOrder::Manual
                };
                cx.notify();
            })
        });
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if checks {
                win.click("server-check-mode", cx);
                win.render_frame(cx);
            }
            win.click(("server", 1usize), cx);
            win.click_with_modifiers(
                ("server", 2usize),
                gpui_kit::Modifiers {
                    shift: true,
                    ..Default::default()
                },
                cx,
            );
            win.render_frame(cx);
            assert_eq!(panel.read(cx).store.read(cx).checked, [1, 2].into());
            win.double_click(("server", 1usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        owner.update(cx, |w, _| {
            let requests: Vec<_> = w
                .server_queue
                .drain(..)
                .map(|r| (r.original.id, r.prefs.mode))
                .collect();
            let mut expected = [(1, Some(Mode::Terminal)), (2, Some(Mode::Files))];
            if checks {
                expected.reverse();
            }
            assert_eq!(requests, expected);
        });
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(("server", 3usize), cx);
            assert_eq!(panel.read(cx).store.read(cx).checked, [3].into());
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn compact_rows_select_without_checks_and_clear_search_in_place(cx: &mut TestAppContext) {
    use gpui_kit::Modifiers;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut profiles = three_profiles();
    profiles.ensure_group("Team").unwrap();
    catalog::save(&path, &Catalog::default(), profiles).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let row_height = |win: &mut gpui_kit::Window| {
        let server = win.find(("server-row", 1usize)).bounds().size.height;
        let folder = win.find("server-group-Team").bounds().size.height;
        assert_eq!(folder, server);
        server
    };
    let compact = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            row_height(win)
        })
        .unwrap();
    assert!(!path.with_extension("tree.json").exists());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let row = win.find(("server-row", 1usize)).bounds();
        assert!(row.right() >= win.find(("server-files", 1usize)).bounds().right());
        assert!(win.find(("server-ssh", 1usize)).visible());
        assert!(win.try_find(("check-server", 1usize)).is_none());
        assert!(win.try_find(("server-caption", 1usize)).is_none());
        let count = |win: &mut gpui_kit::Window, n: usize| {
            let expected =
                itinavis::label("common.marked_count").replace("{count}", &n.to_string());
            assert_eq!(
                win.find("server-selection-count").label(),
                Some(expected.as_str())
            );
        };
        count(win, 0);
        win.click(("server", 1usize), cx);
        count(win, 1);
        win.click("server-clear-selection", cx);
        count(win, 0);
        win.click(("server", 1usize), cx);
        win.click_with_modifiers(
            ("server", 3usize),
            Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
        assert_eq!(panel.read(cx).store.read(cx).checked, [1, 2, 3].into());
        win.click_with_modifiers(
            ("server", 2usize),
            Modifiers {
                control: true,
                ..Default::default()
            },
            cx,
        );
        assert_eq!(panel.read(cx).store.read(cx).checked, [1, 3].into());
        count(win, 2);
        win.click(("server", 1usize), cx);
        count(win, 1);
        assert_eq!(panel.read(cx).store.read(cx).checked, [1].into());
        win.click(("server", 2usize), cx);
        assert_eq!(panel.read(cx).store.read(cx).checked, [2].into());
        assert_eq!(panel.read(cx).tree_cursor(cx), Some(2));
        win.click("server-search", cx);
        win.input("server-1", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(panel.read(cx).visible_servers(cx), [1]);
        win.within("server-search").click("clean", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(panel.read(cx).visible_servers(cx), [1, 2, 3]);
        win.click("server-manage", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let action = menu.find_by_label(&itinavis::label("server.show_details"));
        menu.click(action.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("server-caption", 1usize)).visible());
        assert!(row_height(win) > compact);
        win.click("server-check-mode", cx);
        win.render_frame(cx);
        let mode = win.find("server-check-mode").bounds();
        let all = win.find("server-toggle-selection").bounds();
        let item = win.find(("check-server", 1usize)).bounds();
        assert!(mode.bottom() <= all.top());
        assert!((all.center().x - item.center().x).abs() <= px(1.));
        assert!(row_height(win) > compact);
        assert!(
            crate::settings::read_json::<super::super::TreeState>(
                &path.with_extension("tree.json")
            )
            .unwrap()
            .show_details
        );
    })
    .unwrap();
    cx.update_window(window, |_, win, cx| {
        let owner = panel.read(cx).owner.upgrade().unwrap();
        let store = Store::open(Ok(path.clone()), cx);
        owner.update(cx, |w, cx| {
            w.servers = Some(Manager::sidebar(w, Some(store), win, cx));
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("server-caption", 1usize)).visible());
        assert!(row_height(win) > compact);
        win.click("server-manage", cx);
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let action = menu.find_by_label(&itinavis::label("server.show_details"));
        menu.click(action.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find(("server-caption", 1usize)).is_none());
        assert_eq!(row_height(win), compact);
    })
    .unwrap();
    let restored = cx.update(|cx| Store::open(Ok(path.clone()), cx));
    cx.run_until_parked();
    cx.update(|cx| assert!(!restored.read(cx).show_details));

    crate::settings::write_json(
        &path.with_extension("tree.json"),
        &serde_json::json!({"expanded": ["Team"], "alphabetic": true}),
    )
    .unwrap();
    let legacy = cx.update(|cx| Store::open(Ok(path), cx));
    cx.run_until_parked();
    cx.update(|cx| {
        let store = legacy.read(cx);
        assert!(
            store.order == crate::sidebar_tree::TreeOrder::Alphabetic
                && store.expanded.contains("Team")
        );
        assert!(!store.show_details);
    });
}

#[gpui_kit::test]
async fn double_click_follows_saved_defaults_and_profile_overrides(cx: &mut TestAppContext) {
    use super::super::Mode;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut before = three_profiles();
    before.profiles[0].prefs.mode = Some(Mode::Files);
    catalog::save(&path, &Catalog::default(), before).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    let choose = |cx: &mut TestAppContext, profile: Option<usize>, button: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if let Some(id) = profile {
                win.right_click(("server", id), cx);
            } else {
                win.click("server-manage", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let mut menu = win.within("popup-menu");
            let action = menu.find_by_label(&itinavis::label(if profile.is_some() {
                "ssh.prompt.edit"
            } else {
                "server.catalog.default_settings"
            }));
            menu.click(action.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        if profile.is_some() {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.click("server.options", cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find(button).visible());
            assert_eq!(profile.is_some(), win.try_find("launch-inherit").is_some());
            win.click(button, cx);
            win.render_frame(cx);
            win.click("ssh-save", cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    choose(cx, None, "launch-server-both");
    let data = catalog::load(&path).unwrap();
    assert_eq!(data.defaults.double_click, Some(Mode::Both));
    assert_eq!(data.profiles[0].prefs.double_click, None);
    choose(cx, Some(1), "launch-server-files");
    let data = catalog::load(&path).unwrap();
    assert_eq!(data.profiles[0].prefs.double_click, Some(Mode::Files));
    assert_eq!(data.profiles[1].list_action(&data.defaults), Mode::Both);
    let workspace = cx.update(|cx| panel.read(cx).owner.upgrade().unwrap());
    workspace.update(cx, |w, _| w.connecting = true);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for id in [1usize, 2] {
            for key in ["server-ssh", "server-both", "server-files"] {
                assert!(win.find((key, id)).visible());
            }
        }
        win.click(("server", 1usize), cx);
        win.press("enter", cx);
        win.double_click(("server", 2usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    workspace.update(cx, |w, _| {
        assert_eq!(w.server_queue.len(), 2);
        assert_eq!(
            w.server_queue.pop_front().unwrap().prefs.mode,
            Some(Mode::Files)
        );
        assert_eq!(
            w.server_queue.pop_front().unwrap().prefs.mode,
            Some(Mode::Both)
        );
    });
    choose(cx, Some(1), "launch-inherit");
    let data = catalog::load(&path).unwrap();
    assert_eq!(data.profiles[0].prefs.double_click, None);
    assert_eq!(data.profiles[0].prefs.mode, Some(Mode::Files));
    assert_eq!(data.profiles[0].list_action(&data.defaults), Mode::Both);
}

#[gpui_kit::test]
async fn launch_submenus_apply_immediately_without_losing_selection(cx: &mut TestAppContext) {
    use super::super::Mode;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    catalog::save(&path, &Catalog::default(), three_profiles()).unwrap();
    let (window, panel) = open_sidebar(cx, &path).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("server-select-all", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for (global, item, expected) in [
        (true, 1, Mode::Files),
        (false, 3, Mode::Both),
        (false, 0, Mode::Files),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if global {
                win.click("server-manage", cx);
            } else {
                win.right_click(("server", 1usize), cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let mut menu = win.within("popup-menu");
            let action = menu.find_by_label(&itinavis::label("server.connection.double_click"));
            menu.click(action.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find_all("popup-menu").len(), 2, "global={global}");
            for _ in 0..item {
                win.press("down", cx);
            }
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let data = catalog::load(&path).unwrap();
        assert_eq!(data.defaults.double_click, Some(Mode::Files));
        assert_eq!(data.profiles[0].list_action(&data.defaults), expected);
        assert_eq!(data.profiles[1].prefs.double_click, None);
        cx.update(|cx| assert_eq!(panel.read(cx).store.read(cx).checked.len(), 3));
    }
    assert_eq!(
        catalog::load(&path).unwrap().profiles[0].prefs.double_click,
        None
    );
}
