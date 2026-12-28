mod agent;

use super::{Bar, Bars, Item, MENUS, bars::Launcher};
use itinavis_plugins::{Plugin, enabled};

#[test]
fn module_menu_policy_keeps_core_actions_and_independent_connectors() {
    let files = |p| p == Plugin::Files;
    for item in [Item::Measure, Item::Open, Item::New, Item::Columns] {
        assert!(item.available_with(files), "{item:?}");
    }
    for item in [
        Item::Search,
        Item::Map,
        Item::Details,
        Item::Gallery,
        Item::Edit,
        Item::Copy,
    ] {
        assert!(!item.available_with(files), "{item:?}");
    }
    for item in [
        Item::Settings,
        Item::Plugins,
        Item::About,
        Item::CheckUpdates,
    ] {
        assert!(item.available_with(|_| false), "{item:?}");
    }
    assert!(!Item::New.available_with(|_| false));
    let files_only = |p| matches!(p, Plugin::Ssh | Plugin::Sftp | Plugin::Files);
    assert!(Item::Session.available_with(files_only));
    assert!(Item::Connect.available_with(files_only));
    assert!(Item::EnterHost.available_with(files_only));
    assert!(!Item::EnterHost.available_with(files));
    assert!(!Item::Session.available_with(|p| p == Plugin::Ssh));
    assert!(Item::Servers.available_with(|p| p == Plugin::Import));
    assert!(!Item::Session.available_with(|p| p == Plugin::Import));
    for plugin in [
        Plugin::Ssh,
        Plugin::Sftp,
        Plugin::Ftp,
        Plugin::S3,
        Plugin::Http,
        Plugin::Rclone,
        Plugin::WebDav,
    ] {
        let only = |p| p == plugin || p == Plugin::Terminal;
        assert!(Item::Servers.available_with(only));
        assert!(Item::New.available_with(only));
        for item in [Item::Connect, Item::EnterHost] {
            assert_eq!(
                item.available_with(only),
                matches!(plugin, Plugin::Ssh | Plugin::Sftp)
            );
        }
        assert!(!Item::LocalShell.available_with(only));
    }
    for plugin in [Plugin::Serial, Plugin::Telnet, Plugin::Raw] {
        assert!(Item::Connect.available_with(|p| p == plugin));
        assert!(Item::Stream.available_with(|p| p == plugin));
        assert!(Item::Rows.available_with(|p| p == plugin));
        assert!(!Item::Servers.available_with(|p| p == plugin));
    }
}

#[test]
fn connection_menu_distinguishes_the_host_field_from_the_full_form() {
    use super::bars::toolbar_icon;
    use crate::assets::IconName;
    assert_eq!(Item::EnterHost.default_key(), "Alt+Q");
    assert_eq!(Item::EnterHost.label(), "ssh.sidebar.quick_connect");
    assert!(matches!(toolbar_icon(Item::EnterHost), IconName::Zap));
    assert_eq!(Item::Connect.default_key(), "Alt+Shift+Q");
    assert_eq!(Item::Connect.label(), "ssh.quick.connect");
    assert!(matches!(toolbar_icon(Item::Connect), IconName::Link));
    let old: Item = serde_json::from_str(r#""quick_connect""#).unwrap();
    assert_eq!(old, Item::Connect);
}

#[test]
fn registered_commands_and_customized_menu_visibility_agree() {
    let mut bars = Bars::default();
    for &item in Item::ALL {
        assert_eq!(item.available(), item.available_with(enabled), "{item:?}");
    }
    for (index, menu) in MENUS.iter().enumerate() {
        let saved = bars.menu(index);
        let visible = bars.visible_menu(index);
        assert_eq!(
            bars.has_menu(index),
            !visible.is_empty() || menu.addons().next().is_some(),
            "{}",
            menu.id
        );
        assert!(visible.iter().all(|row| row.item().unwrap().available()));
        assert_eq!(saved, bars.menu(index));
    }
    let index = MENUS.iter().position(|m| m.id == "select-menu").unwrap();
    let mut rows = bars.menu(index);
    for row in &mut rows {
        row.hidden = true;
    }
    bars.set_menu(index, rows);
    assert!(!bars.has_menu(index));
    assert!(bars.visible_menu(index).is_empty());

    // Hiding every command in a root must not make its submenus unreachable.
    let view = MENUS.iter().position(|m| m.id == "view-menu").unwrap();
    let mut rows = bars.menu(view);
    for row in &mut rows {
        row.hidden = true;
    }
    bars.set_menu(view, rows);
    assert!(!bars.has_menu(view));
    assert!(bars.has_menu_button(view));
    assert!(MENUS[view].submenus().all(|i| !bars.has_menu_button(i)));
}

#[test]
fn file_actions_are_grouped_in_function_key_order() {
    assert_eq!(MENUS[0].title, "menu.file");
    assert_eq!(MENUS[0].items().next(), Some(Item::New));
    assert_eq!(MENUS[0].items().last(), Some(Item::CloseWindow));
    let titles = MENUS
        .iter()
        .filter(|m| m.parent().is_none())
        .map(|m| m.title)
        .collect::<Vec<_>>();
    assert_eq!(
        titles,
        [
            "menu.file",
            "menu.edit",
            "settings.sections.tools",
            "menu.view",
            "menu.window",
            "menu.help"
        ]
    );
    for (parent, children) in [
        ("files-menu", &["network-menu"][..]),
        ("actions-menu", &["select-menu", "search-menu"]),
        ("view-menu", &["config-menu"]),
    ] {
        let menu = MENUS.iter().find(|m| m.id == parent).unwrap();
        assert_eq!(
            menu.submenus().map(|i| MENUS[i].id).collect::<Vec<_>>(),
            children
        );
    }
    let bars = Bars::default();
    let keys = bars.entries(Bar::Bottom);
    assert_eq!(MENUS[1].items().take(keys.len()).collect::<Vec<_>>(), keys);
    let groups = bars
        .menu(1)
        .iter()
        .map(|row| MENUS[1].group(row))
        .collect::<Vec<_>>();
    assert_eq!(
        MENUS[1]
            .items()
            .skip(keys.len())
            .take(4)
            .collect::<Vec<_>>(),
        [
            Item::DeletePermanently,
            Item::FindText,
            Item::ReplaceText,
            Item::Batch
        ]
    );
    assert_eq!(groups, [0, 0, 0, 1, 1, 1, 1, 1, 2, 2, 3, 3, 3, 4, 4]);
    for (i, menu) in MENUS.iter().enumerate() {
        assert!(!MENUS[..i].iter().any(|m| m.id == menu.id));
        let items = menu.items().collect::<Vec<_>>();
        for (j, cmd) in items.iter().enumerate() {
            assert!(!items[..j].contains(cmd), "{cmd:?}");
        }
    }
}

#[test]
fn old_menu_customizations_follow_moved_commands_and_reset_cleanly() {
    let old = r#"{"menus":{
        "files-menu":[{"action":{"builtin":"edit"}},{"action":{"builtin":"rename"},"hidden":true},{"action":{"builtin":"open"}}],
        "select-menu":[{"action":{"builtin":"filter"},"hidden":true}],
        "command-menu":[{"action":{"builtin":"search"}},{"action":{"builtin":"local_shell"},"hidden":true}],
        "launch-menu":[{"action":{"launcher":{"name":"test","occurrence":0}},"hidden":true}]
    },"commands":[{"name":"test","command":"cd .."}]}"#;
    let mut bars: Bars = serde_json::from_str(old).unwrap();
    let index = |id| MENUS.iter().position(|m| m.id == id).unwrap();
    let actions = index("actions-menu");
    let rows = bars.menu(actions);
    assert_eq!(rows[0].item(), Some(Item::Edit));
    assert_eq!(rows[1].item(), Some(Item::Rename));
    assert!(rows[1].hidden);
    assert!(!bars.menu(0).iter().any(|r| r.item() == Some(Item::Rename)));
    assert!(
        bars.menu(index("search-menu"))
            .iter()
            .any(|r| r.item() == Some(Item::Filter) && r.hidden)
    );
    let tools = bars.menu(index("tools-menu"));
    assert!(
        tools
            .iter()
            .any(|r| r.item() == Some(Item::LocalShell) && r.hidden)
    );
    assert!(
        tools
            .iter()
            .any(|r| r.launcher(&bars).is_some() && r.hidden)
    );
    bars.set_menu(actions, bars.default_menu(actions));
    let reopened: Bars = serde_json::from_slice(&serde_json::to_vec(&bars).unwrap()).unwrap();
    assert_eq!(reopened.menu(actions), bars.default_menu(actions));
    assert_eq!(reopened.menu(index("tools-menu")), tools);
}

#[test]
fn menu_layouts_are_independent_and_keep_the_actual_shortcuts() {
    let mut bars: Bars = serde_json::from_str(r#"{"top":false,"top_items":["quick"]}"#).unwrap();
    for (index, menu) in MENUS.iter().enumerate() {
        let standard = menu.items().collect::<Vec<_>>();
        let mut rows = bars.menu(index);
        assert_eq!(
            rows.iter().filter_map(|row| row.item()).collect::<Vec<_>>(),
            standard
        );
        rows.swap(0, 1);
        rows[0].hidden = true;
        bars.set_menu(index, rows.clone());
        let saved: Bars = serde_json::from_slice(&serde_json::to_vec(&bars).unwrap()).unwrap();
        assert_eq!(saved.menu(index), rows);
        for row in rows {
            for legacy in [false, true] {
                assert_eq!(row.shortcut(legacy), row.item().unwrap().shortcut(legacy));
            }
        }
        for other in 0..MENUS.len() {
            if other != index {
                assert_eq!(saved.menu(other), saved.default_menu(other));
            }
        }
        bars.set_menu(index, bars.default_menu(index));
        assert!(
            !serde_json::to_value(&bars)
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("menus")
        );
    }
    assert_eq!(bars.entries(Bar::Top), &[Item::Quick]);
    assert!(!bars.top);
}

#[test]
fn a_partial_or_invalid_layout_cannot_hide_settings_or_inject_another_menus_items() {
    let mut bars = Bars::default();
    let config = MENUS.iter().position(|m| m.id == "config-menu").unwrap();
    let mut rows = bars.menu(config);
    rows.truncate(2);
    rows[0].hidden = true;
    rows.push(rows[1].clone());
    rows.push(bars.menu(0)[0].clone());
    bars.set_menu(config, rows);
    assert_eq!(bars.menu(config), bars.default_menu(config));
    bars.set_menu(config, vec![]);
    assert!(bars.menu(config).iter().any(|r| r.required() && !r.hidden));
}

#[test]
fn custom_launchers_use_current_commands_and_removed_entries_stay_removed() {
    let mut bars = Bars::default();
    let launch = MENUS.iter().position(|m| m.has_launchers()).unwrap();
    for command in ["first", "second"] {
        bars.commands.push(Launcher {
            name: "Example".into(),
            command: command.into(),
        });
    }
    let mut rows = bars.menu(launch);
    let last = rows.len() - 1;
    rows.swap(0, last);
    rows[last - 1].hidden = true;
    bars.set_menu(launch, rows);
    assert_eq!(
        bars.menu(launch)[0].launcher(&bars).unwrap().command,
        "second"
    );
    bars.commands[1].command = "edited".into();
    assert_eq!(
        bars.menu(launch)[0].launcher(&bars).unwrap().command,
        "edited"
    );
    bars.commands.pop();
    let rows = bars.menu(launch);
    assert_eq!(rows.len(), last);
    assert!(
        rows.iter()
            .any(|row| row.hidden && row.launcher(&bars).is_some())
    );
    bars.set_menu(launch, bars.default_menu(launch));
    assert_eq!(bars.commands[0].command, "first");
    assert!(bars.menu(launch).iter().all(|row| !row.hidden));
}

#[test]
fn function_keys_keep_command_names_without_dialog_suffixes() {
    for (title, compact) in [
        ("Переименовать…", "Переименовать"),
        ("Move...", "Move"),
        ("Новая папка…", "Новая папка"),
        ("Copy", "Copy"),
    ] {
        assert_eq!(Bar::Bottom.caption(title), compact);
        assert_eq!(Bar::Top.caption(title), title);
        assert_eq!(Bar::Side.caption(title), title);
    }
}

#[test]
fn customization_updates_one_bar_and_keeps_shortcuts() {
    let old:Bars=serde_json::from_str(r#"{"top_items":["columns","rows","close","quick","servers","search","language","theme","settings","transfers"]}"#).unwrap();
    assert_eq!(old.entries(Bar::Top), Bars::default().entries(Bar::Top));
    let recent: Bars = serde_json::from_str(
        r#"{"top_items":["quick","servers","search","language","theme","settings","transfers"]}"#,
    )
    .unwrap();
    assert!(recent.entries(Bar::Top).is_empty());
    let custom: Bars = serde_json::from_str(
        r#"{"top_items":["search","quick","language","theme","settings","transfers"]}"#,
    )
    .unwrap();
    assert_eq!(custom.entries(Bar::Top), [Item::Quick]);
    assert!(!old.entries(Bar::Top).contains(&Item::Close));
    let custom: Bars = serde_json::from_str(r#"{"top_items":["columns","rows","close"]}"#).unwrap();
    assert_eq!(
        custom.entries(Bar::Top),
        &[Item::Columns, Item::Rows, Item::Close]
    );
    let mut bars = Bars::default();
    let before = bars.entries(Bar::Bottom).to_owned();
    bars.edit(Bar::Top, Item::Quick, None);
    assert_eq!(bars.entries(Bar::Top), [Item::Quick]);
    bars.edit(Bar::Top, Item::New, None);
    bars.edit(Bar::Top, Item::New, Some(-1));
    assert_eq!(bars.entries(Bar::Bottom), before);
    assert_eq!(Item::New.shortcut(false), "Ctrl+T");
    assert_eq!(Item::Columns.shortcut(true), "Ctrl+T");
    let restored: Bars = serde_json::from_slice(&serde_json::to_vec(&bars).unwrap()).unwrap();
    assert_eq!(restored.entries(Bar::Top), bars.entries(Bar::Top));
}

use crate::{Settings, Workspace, bind_keys};
use gpui_kit::{
    AppContext, Capslock, Modifiers, ModifiersChangedEvent, SharedString, TestAppContext,
    component::{ActiveTheme, WindowExt},
    px, size,
    test::TestWindowExt,
};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

#[gpui_kit::test]
async fn mac_menu_follows_the_active_window_and_its_customizations(cx: &mut TestAppContext) {
    use super::native::NativeCommand;
    use gpui_kit::{OperatingSystem, OwnedMenuItem, PlatformInfo, PlatformTarget};
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    cx.set_platform_info(PlatformInfo {
        os: OperatingSystem::Mac,
        target: PlatformTarget::Native,
    });
    let (first, original) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            Workspace::workspace_window(folder.clone(), cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let view = MENUS.iter().position(|m| m.id == "view-menu").unwrap();
    let command = cx
        .update_window(first, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("files-menu").is_none());
            for id in [
                "search.files",
                "window-quick-preview",
                "preferences",
                "window-new",
            ] {
                assert!(win.find(id).visible(), "{id}");
            }
            let menus = cx.get_menus().unwrap();
            assert_eq!(menus[0].name.as_ref(), "Itinavis");
            assert_eq!(menus.len(), 7);
            let commands = |index: usize| {
                menus[index]
                    .items
                    .iter()
                    .filter_map(|row| match row {
                        OwnedMenuItem::Action { action, .. } => {
                            match action.as_any().downcast_ref::<NativeCommand>()? {
                                NativeCommand::Builtin(item) => Some(*item),
                                _ => None,
                            }
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            for item in [Item::About, Item::CheckUpdates, Item::Settings, Item::Bars] {
                assert!(commands(0).contains(&item), "{item:?}");
                assert!(!(1..menus.len()).any(|i| commands(i).contains(&item)));
            }
            for menu in &menus[1..=2] {
                assert!(
                    menu.items
                        .iter()
                        .any(|row| matches!(row, OwnedMenuItem::Submenu(_)))
                );
            }
            assert!(commands(3).contains(&Item::SavedCredentials));
            let rows = menus.into_iter().nth(4).unwrap().items;
            rows.into_iter()
                .find_map(|row| match row {
                    OwnedMenuItem::Action { action, .. }
                        if action.as_any().downcast_ref::<NativeCommand>()
                            == Some(&NativeCommand::Builtin(Item::Hidden)) =>
                    {
                        Some(action)
                    }
                    _ => None,
                })
                .expect("Show hidden files in the native View menu")
        })
        .unwrap();
    let (second, active) = cx
        .update(|cx| Workspace::workspace_window(folder, cx))
        .await
        .unwrap();
    cx.run_until_parked();
    let hidden = |w: &Workspace| w.tab_options(w.active).show_hidden;
    let before = cx.update(|cx| {
        assert_eq!(cx.active_window(), Some(second));
        let before = hidden(active.read(cx));
        cx.dispatch_action(command.as_ref());
        before
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(hidden(original.read(cx)), before);
        assert_eq!(hidden(active.read(cx)), !before);
        active.update(cx, |w, cx| {
            let bars = &mut w.settings.bars;
            let mut rows = bars.menu(view);
            rows.iter_mut()
                .find(|r| r.item() == Some(Item::Hidden))
                .unwrap()
                .hidden = true;
            bars.set_menu(view, rows);
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update_window(second, |_, win, cx| {
        win.render_frame(cx);
        let menus = cx.get_menus().unwrap();
        assert!(!menus[4].items.iter().any(|row| {
            matches!(row, OwnedMenuItem::Action { action, .. } if action.partial_eq(command.as_ref()))
        }));
    }).unwrap();
}

#[gpui_kit::test]
async fn secondary_press_keeps_edit_and_search_triggers_stable(cx: &mut TestAppContext) {
    crate::tests::use_window_menu(cx);
    use gpui_kit::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    for width in [1400., 760.] {
        cx.simulate_window_resize(window, size(px(width), px(720.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            for id in ["actions-menu", "search.files"] {
                let before = win.find(id).bounds();
                win.hover(id, cx);
                let position = before.center();
                let button = MouseButton::Right;
                win.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                assert_eq!(before, win.find(id).bounds(), "down {id}");
                win.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                assert_eq!(before, win.find(id).bounds(), "up {id}");
                assert!(w.read(cx).menus.popup.is_none());
                assert!(!win.has_active_dialog(cx));
            }
            let before = win.find("actions-menu").bounds();
            win.click("files-menu", cx);
            win.hover("actions-menu", cx);
            win.render_frame(cx);
            assert_eq!(before, win.find("actions-menu").bounds(), "hover");
            win.right_click("actions-menu", cx);
            win.render_frame(cx);
            assert_eq!(before, win.find("actions-menu").bounds(), "right-click");
            win.press("escape", cx);
        })
        .unwrap();
    }
}

// Shrink and expand across all three layouts, then change scale at a fixed width.
const FOOTER_SIZES: &[(f32, f32)] = &[
    (1600., 1.),
    (1060., 1.25),
    (560., 1.5),
    (336., 2.),
    (560., 1.25),
    (760., 1.5),
    (1600., 2.),
    (1600., 1.),
];

#[gpui_kit::test]
async fn footer_always_describes_the_action_and_key_at_every_width(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    for &(width, scale) in FOOTER_SIZES {
        cx.simulate_window_scale_factor_change(window, scale);
        cx.simulate_window_resize(window, size(px(width), px(720.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.scale_factor(), scale);
            for &item in Bars::default().entries(Bar::Bottom) {
                let button = win.find(item.label());
                let description = button.description().unwrap();
                assert!(
                    description.contains(button.label().unwrap()),
                    "{item:?} {description}"
                );
                assert!(
                    description.contains(item.shortcut(false)),
                    "{item:?} {description}"
                );
            }
            for (item, reason) in [
                (Item::Rename, "menu.requires.single"),
                (Item::View, "menu.requires.file"),
                (Item::Edit, "menu.requires.file"),
                (Item::Delete, "menu.requires.selection"),
            ] {
                let button = win.find(item.label());
                assert!(
                    button
                        .description()
                        .unwrap()
                        .ends_with(&itinavis::label(reason)),
                    "{item:?}"
                );
            }
        })
        .unwrap();
    }

    workspace.update(cx, |w, cx| {
        let bars = &mut w.settings.bars;
        bars.edit(Bar::Bottom, Item::Edit, Some(-2));
        bars.edit(Bar::Bottom, Item::About, None);
        cx.notify();
    });
    for width in [368., 1900.] {
        cx.simulate_window_resize(window, size(px(width), px(720.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let edit = win.find(Item::Edit.label());
            assert!(edit.bounds().left() < win.find(Item::Rename.label()).bounds().left());
            assert!(edit.description().unwrap().contains("F4"));
            let id = Item::About.label();
            let button = win.find(id);
            assert_eq!(button.description(), button.label());
            assert!(
                win.find(SharedString::from(format!("footer-icon-{id}")))
                    .visible()
            );
            assert_eq!(
                win.try_find(SharedString::from(format!("footer-title-{id}")))
                    .is_some(),
                width == 1900.
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn footer_interpolates_from_the_actual_button_fill_and_cancels_outside(
    cx: &mut TestAppContext,
) {
    use crate::settings::Appearance;
    use gpui_kit::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point};
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, _) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(false);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1200.), px(750.)));
    cx.run_until_parked();
    let id = Item::Create.label();
    let frame = |cx: &mut TestAppContext, ms| {
        cx.background_executor
            .advance_clock(Duration::from_millis(ms));
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let bounds = win.find(id).bounds().scale(win.scale_factor());
            win.painted_quads()
                .iter()
                .find_map(|q| {
                    (q.bounds.contains(&bounds.center())
                        && (q.bounds.size.width - bounds.size.width).as_f32().abs() <= 1.)
                        .then(|| q.background.as_solid())
                        .flatten()
                })
                .expect("footer button background")
        })
        .unwrap()
    };
    for mode in [Appearance::Light, Appearance::Dark] {
        let (rest, hover, down) = cx
            .update_window(window, |_, win, cx| {
                win.activate_window();
                mode.apply(win, cx);
                win.simulate_mouse_move(point(px(1.), px(1.)), cx);
                win.render_frame(cx);
                let t = cx.theme();
                (t.button.opacity(0.86), t.button_hover, t.button_active)
            })
            .unwrap();
        assert_eq!(frame(cx, 120), rest);
        cx.update_window(window, |_, win, cx| win.hover(id, cx))
            .unwrap();
        let moving = frame(cx, 32);
        assert_ne!(moving, rest);
        assert_ne!(moving, hover);
        assert_eq!(frame(cx, 80), hover);
        cx.update_window(window, |_, win, cx| {
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: win.find(id).bounds().center(),
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.render_frame(cx);
        })
        .unwrap();
        let pressing = frame(cx, 20);
        assert_ne!(pressing, hover);
        assert_ne!(pressing, down);
        assert_eq!(frame(cx, 50), down);
        cx.update_window(window, |_, win, cx| {
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: point(px(1.), px(1.)),
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx));
        })
        .unwrap();
        assert_eq!(frame(cx, 120), rest);
    }
}

#[gpui_kit::test]
async fn footer_paints_available_commands_in_both_themes(cx: &mut TestAppContext) {
    use crate::settings::Appearance;
    use gpui_kit::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
    let source = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    for file in ["a.txt", "b.txt"] {
        std::fs::write(source.path().join(file), file).unwrap();
    }
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: source.path().into(),
    };
    let mut settings = Settings::read();
    settings.startup.dual = true;
    settings.save().unwrap();
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        w.read(cx).files[&1]
            .pane
            .clone()
            .update(cx, |p, cx| p.go_to(dest.path().into(), cx));
    });
    cx.run_until_parked();
    cx.simulate_window_resize(window, size(px(1400.), px(720.)));
    let keys = Bars::default();
    // The initial cursor on '..' has no explicit mark. View and Edit follow
    // the cursor even with several marks, but Rename needs one target.
    for count in 0..=2 {
        cx.update(|cx| {
            w.update(cx, |w, cx| {
                w.update_pane(cx, |p, cx| match count {
                    0 => assert!(p.on_parent()),
                    1 => p.step(1, cx),
                    _ => p.mark_all(cx),
                });
            });
        });
        cx.run_until_parked();
        for mode in [Appearance::Dark, Appearance::Light] {
            cx.update_window(window, |_, win, cx| {
                assert_eq!(w.read(cx).active_pane(cx).selected_items().len(), count);
                mode.apply(win, cx);
                win.simulate_mouse_move(gpui_kit::point(px(1.), px(1.)), cx);
                win.render_frame(cx);
                let painted = |win: &gpui_kit::Window,
                               bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
                               color: gpui_kit::Hsla| {
                    let bounds = bounds.scale(win.scale_factor());
                    win.painted_quads().iter().any(|q| {
                        q.background.as_solid() == Some(color)
                            && q.bounds.contains(&bounds.center())
                            && (q.bounds.size.width.as_f32() - bounds.size.width.as_f32()).abs()
                                <= 1.
                    })
                };
                let t = cx.theme();
                for &item in keys.entries(Bar::Bottom) {
                    let disabled = count == 0 || (item == Item::Rename && count == 2);
                    let button = win.find(item.label());
                    let tip = button.description().unwrap();
                    assert!(tip.starts_with(button.label().unwrap()), "{item:?} {tip}");
                    assert!(tip.contains(item.shortcut(false)), "{item:?} {tip}");
                    assert_eq!(
                        button.disabled() == Some(true),
                        disabled,
                        "{item:?} ({count})"
                    );
                    let badge = win.find(SharedString::from(format!(
                        "footer-shortcut-{}",
                        item.shortcut(false)
                    )));
                    let fill = if disabled {
                        t.muted.opacity(if t.is_dark() { 0.52 } else { 0.76 })
                    } else {
                        t.button_active
                            .opacity(if t.is_dark() { 0.68 } else { 0.38 })
                    };
                    assert!(painted(win, badge.bounds(), fill), "{item:?} ({count}) key");
                    let surface = if disabled {
                        t.muted.opacity(0.56)
                    } else {
                        t.button.opacity(0.86)
                    };
                    assert_ne!(surface, t.sidebar);
                    assert!(
                        painted(win, button.bounds(), surface),
                        "{item:?} ({count}) button"
                    );
                }
                let id = Item::Rename.label();
                let bounds = win.find(id).bounds();
                if count != 1 {
                    win.click(id, cx);
                    win.render_frame(cx);
                    assert!(!win.has_active_dialog(cx));
                    assert!(!painted(win, bounds, cx.theme().button_hover));
                    return;
                }
                win.hover(id, cx);
                win.render_frame(cx);
                assert!(painted(win, bounds, cx.theme().button_hover));
                win.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position: bounds.center(),
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                assert!(painted(win, bounds, cx.theme().button_active));
                // Release outside the button to cancel the press.
                win.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: gpui_kit::point(px(1.), px(1.)),
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
            })
            .unwrap();
        }
    }
}

fn modifiers(win: &mut gpui_kit::Window, cx: &mut gpui_kit::App, modifiers: Modifiers) {
    win.dispatch_event(
        gpui_kit::PlatformInput::ModifiersChanged(ModifiersChangedEvent {
            modifiers,
            capslock: Capslock { on: false },
        }),
        cx,
    );
}

#[gpui_kit::test]
async fn alt_tab_and_drive_shortcuts_do_not_activate_the_file_menu(cx: &mut TestAppContext) {
    crate::tests::use_window_menu(cx);
    use super::AltSnapshot;
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let mut settings = Settings::read();
    settings.startup.dual = true;
    settings.save().unwrap();
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    let alt = Modifiers {
        alt: true,
        ..Default::default()
    };
    let set = |cx: &mut TestAppContext, keys| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            modifiers(win, cx, keys);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let menu = |cx: &mut TestAppContext| {
        cx.update(|cx| workspace.read(cx).menus.popup.as_ref().map(|p| p.index))
    };
    // Windows may consume both Tab and the original Alt release. It can
    // restore a modifier snapshot just before announcing activation.
    let reverse = Modifiers { shift: true, ..alt };
    for (held, snapshot) in [
        (alt, None),
        (alt, Some(alt)),
        (alt, Some(Modifiers::default())),
        (reverse, Some(alt)),
    ] {
        set(cx, alt);
        cx.update_window(window, |_, win, cx| {
            assert!(win.is_window_active());
            assert!(workspace.read(cx).menus.alt_pressed_here.is_some());
        })
        .unwrap();
        if held.shift {
            set(cx, held);
        }
        gpui_kit::VisualTestContext::from_window(window, cx).deactivate_window();
        if let Some(keys) = snapshot {
            set(cx, keys);
        }
        cx.update_window(window, |_, win, _| {
            assert!(!win.is_window_active());
            win.activate_window();
        })
        .unwrap();
        cx.run_until_parked();
        set(cx, Modifiers::default());
        assert_eq!(menu(cx), None);
        cx.update_window(window, |_, win, cx| {
            assert!(win.is_window_active());
            assert!(workspace.read(cx).focus.is_focused(win));
        })
        .unwrap();
    }
    for chord in [
        reverse,
        Modifiers {
            control: true,
            ..alt
        },
    ] {
        for keys in [alt, chord, alt, Modifiers::default()] {
            set(cx, keys);
        }
        assert_eq!(menu(cx), None);
    }
    for shortcut in ["alt-f1", "alt-f2"] {
        set(cx, alt);
        cx.update_window(window, |_, win, cx| win.press(shortcut, cx))
            .unwrap();
        set(cx, Modifiers::default());
        assert_eq!(menu(cx), None);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("popup-menu").visible(), "{shortcut}");
            win.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    // Print Screen can be consumed entirely by Windows. Simulate only its
    // observable state, never touching the developer's clipboard.
    let before = AltSnapshot {
        sequence: 10,
        image: true,
        ..Default::default()
    };
    for after in [
        AltSnapshot {
            sequence: 11,
            ..before
        },
        AltSnapshot {
            print_screen: i16::MIN,
            ..before
        },
        AltSnapshot {
            print_screen: 1,
            ..before
        },
    ] {
        cx.update(|cx| cx.set_global(before));
        set(cx, alt);
        cx.update(|cx| cx.set_global(after));
        set(cx, Modifiers::default());
        assert_eq!(menu(cx), None);
    }
    // Neither an existing bitmap nor an unrelated text copy masks a plain Alt.
    cx.update(|cx| cx.set_global(before));
    for expected in [Some(0), None] {
        set(cx, alt);
        if expected.is_none() {
            cx.update(|cx| {
                cx.set_global(AltSnapshot {
                    sequence: 11,
                    ..Default::default()
                })
            });
        }
        set(cx, Modifiers::default());
        assert_eq!(menu(cx), expected);
    }
    cx.update_window(window, |_, win, cx| win.press("f10", cx))
        .unwrap();
    assert_eq!(menu(cx), Some(0));
}

#[gpui_kit::test]
async fn toolbar_selectors_animate_each_open_and_restore_focus(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(false);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1400.), px(750.)));
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        let focus = workspace.read(cx).focus.clone();
        win.focus(&focus, cx);
        // Selectors are opt-in now. Keep the animation coverage for custom bars.
        workspace.update(cx, |w, cx| {
            w.settings.bars.edit(Bar::Top, Item::Theme, None);
            w.settings.bars.edit(Bar::Top, Item::Language, None);
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();

    for id in ["theme", "theme", Item::Language.label()] {
        let start = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.click(id, cx);
                win.render_frame(cx);
                let start = win.find("popup-menu").bounds().origin.y;
                win.press("down", cx);
                start
            })
            .unwrap();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(200));
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("popup-menu").bounds().origin.y > start, "{id}");
            win.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("popup-menu").is_none());
            assert!(workspace.read(cx).focus.is_focused(win), "{id}");
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn window_quick_preview_tracks_selection_and_shortcut(cx: &mut TestAppContext) {
    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("preview.txt"), "Quick preview").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let eye = "window-quick-preview";
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(workspace.read(cx).active_pane(cx).on_parent());
        assert_eq!(win.find(eye).disabled(), Some(true));
        assert!(win.try_find("pinned-commands-divider").is_none());
        let bounds = win.find(eye).bounds().scale(win.scale_factor());
        assert!(
            !win.painted_quads()
                .iter()
                .any(|q| q.bounds == bounds && q.border_color.a > 0.)
        );
        assert!(win.try_find("pinned-commands-menu").is_none());
        win.press("down", cx);
    })
    .unwrap();
    for (click, active) in [(true, true), (false, false), (false, true), (true, false)] {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_ne!(win.find(eye).disabled(), Some(true));
            if click {
                win.click(eye, cx);
            } else {
                win.press("ctrl-q", cx);
            }
            win.render_frame(cx);
            assert_eq!(workspace.read(cx).preview.is_some(), active);
            assert_eq!(win.find(eye).checked(), Some(active));
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn window_pinned_commands_show_full_names_scroll_and_share_the_library_menu(
    cx: &mut TestAppContext,
) {
    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let path = crate::settings::config_file("terminal-commands.json").unwrap();
    let mut names = vec![String::from("Git/Status"), String::from("Docker/Status")];
    // Force overflow even without native window controls on the title bar.
    names.extend((1..=4).map(|i| format!("More/{i}{}", "W".repeat(90))));
    let mut entries = serde_json::json!({"Unpinned": "echo {{value}}"});
    for name in &names {
        entries[name] = "echo {{value}}".into();
    }
    crate::settings::write_json(&path, &entries).unwrap();
    crate::settings::write_json(&path.with_extension("pinned.json"), &names).unwrap();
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
    cx.simulate_window_resize(window, size(px(1760.), px(750.)));
    cx.run_until_parked();
    let menu = "pinned-commands-menu";
    let first = "pinned-command-Git/Status";
    let second = "pinned-command-Docker/Status";
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("library-panel").is_none());
        assert!(win.try_find("pinned-command-Unpinned").is_none());
        assert!(win.try_find(menu).is_none());
        assert_eq!(win.find(first).label(), Some("Git/Status"));
        assert_eq!(win.find(second).label(), Some("Docker/Status"));
        assert!(win.find(first).bounds().right() <= win.find(second).bounds().left());
        let last = win
            .find(format!("pinned-command-{}", names.last().unwrap()))
            .bounds();
        assert!(win.find(second).bounds().right() <= last.left());
        assert!(last.size.width > win.rem_size() * 8.);
        let viewport = win.find("pinned-viewport").bounds();
        assert_eq!(
            win.find("pinned-scroll").bounds().bottom(),
            viewport.bottom()
        );
        let divider = win.find("pinned-commands-divider").bounds();
        assert!(viewport.right() < divider.left());
        assert!(divider.right() < win.find("search.files").bounds().left());
        win.click(second, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("library-panel").is_none());
        assert!(win.find("snippet.value").visible());
        win.click("cancel", cx);
    })
    .unwrap();
    cx.simulate_window_resize(window, size(px(1060.), px(600.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(first).bounds().right() <= win.find(second).bounds().left());
    })
    .unwrap();
    cx.simulate_window_resize(window, size(px(760.), px(520.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let view = win.find("pinned-viewport").bounds();
        assert!(win.find("help-menu").bounds().right() <= view.left());
        assert!(view.right() < win.find("pinned-commands-divider").bounds().left());
        assert!(win.find("window-new").bounds().right() <= win.viewport_size().width);
        win.scroll(
            "pinned-commands",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-12000.))),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let last = format!("pinned-command-{}", names.last().unwrap());
        let scroll = &workspace.read(cx).menus.pinned_scroll;
        assert!(
            win.find(last.clone()).visible(),
            "last {:?} view {:?} offset {:?} max {:?}",
            win.find(last.clone()).bounds(),
            win.find("pinned-viewport").bounds(),
            scroll.offset(),
            scroll.max_offset()
        );
        win.right_click(last, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("popup-menu").visible());
        assert!(win.try_find("library-panel").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn keyboard_menus_restore_focus_and_temporary_settings_follow_one_tab(
    cx: &mut TestAppContext,
) {
    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let mut settings = Settings::read();
    settings.language = "ru";
    settings.configured = true;
    let custom = itinavis_terminal::Scheme::custom("f5ece1", "193047").unwrap();
    settings.scheme = custom;
    settings.save().unwrap();
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    // The test platform creates inactive windows. Real Alt presses only
    // belong to the window the OS has activated.
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.simulate_window_resize(window, size(px(760.), px(480.)));
    cx.run_until_parked();
    let press = |cx: &mut TestAppContext, key: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if key == "alt" {
                for alt in [true, false] {
                    modifiers(
                        win,
                        cx,
                        Modifiers {
                            alt,
                            ..Default::default()
                        },
                    );
                }
            } else {
                win.press(key, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for id in [
            "toolbar",
            "theme",
            Item::Language.label(),
            "quick-preview",
            "ssh",
        ] {
            assert!(win.try_find(id).is_none());
        }
        let settings = win.find("preferences").bounds();
        let new_window = win.find("window-new").bounds();
        let help = win.find("help-menu").bounds();
        let actions = if Item::Transfers.available() {
            let operations = win.find("operations").bounds();
            assert!(operations.right() <= settings.left());
            assert!(operations.size.width <= win.rem_size() * 1.5);
            operations
        } else {
            settings
        };
        let search = win.find("search.files").bounds();
        assert!(help.right() <= search.left(), "{help:?} {search:?}");
        let eye = win.find("window-quick-preview").bounds();
        assert!(search.right() <= eye.left(), "{search:?} {eye:?}");
        assert!(eye.right() <= actions.left(), "{eye:?} {actions:?}");
        assert!(settings.right() <= new_window.left());
        assert!(new_window.right() <= win.viewport_size().width);
        assert!(help.contains(&gpui_kit::point(help.center().x, settings.center().y)));
        let rail = win.find("workspace-rail").bounds();
        let servers = win.find("server-button").bounds();
        let commands = win.find("commands-library").bounds();
        assert!(rail.top() <= servers.top() && servers.bottom() < commands.top());
        assert!(commands.bottom() <= rail.bottom(), "{commands:?} {rail:?}");
        for menu in super::MENUS {
            let id = &menu.id;
            if menu.parent().is_some() {
                assert!(win.try_find(*id).is_none());
                continue;
            }
            assert!(win.find(*id).visible(), "{id}");
            assert!(
                win.find(*id).bounds().right() <= win.viewport_size().width,
                "{id}"
            );
        }
    })
    .unwrap();
    for key in ["f10", "down", "enter"] {
        press(cx, key);
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(w.read(cx).menus.popup.as_ref().map(|p| p.index), Some(0));
        assert!(w.read(cx).tab_popup.is_none());
        assert!(!win.has_active_dialog(cx));
        assert!(win.find("submenu").visible());
        assert!(win.find(("tabs.new_tab.files", 0usize)).visible());
        assert!(win.find("submenu").bounds().size.width < px(360.));
    })
    .unwrap();
    press(cx, "escape");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("popup-menu").is_none());
        assert!(w.read(cx).focus.is_focused(win));
    })
    .unwrap();
    for key in ["ctrl-f", "alt-f7"] {
        press(cx, key);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("search_mask").visible());
            assert!(win.find("search-go").visible());
        })
        .unwrap();
        press(cx, "escape");
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
    }
    // Add the optional shortcut to exercise changing themes from the toolbar.
    cx.update(|cx| {
        w.update(cx, |w, cx| {
            w.settings.bars.edit(Bar::Top, Item::Theme, None);
            cx.notify();
        })
    });
    use crate::settings::Appearance;
    for (down, mode) in [
        (3, Appearance::Dark),
        (2, Appearance::Light),
        (1, Appearance::System),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("theme", cx);
        })
        .unwrap();
        cx.run_until_parked();
        for _ in 0..down {
            press(cx, "down");
        }
        press(cx, "enter");
        cx.update_window(window, |_, win, cx| {
            let settings = &w.read(cx).settings;
            assert!(settings.appearance == mode, "{}", mode.key());
            assert_eq!(settings.scheme, custom);
            let preview = mode.preview(win);
            assert_eq!(cx.theme().background, preview.background);
            assert_eq!(cx.theme().button, preview.button);
            let terminal = crate::terminal::Appearance::default();
            let style = terminal.palette(settings.scheme, cx).plain();
            assert_eq!(
                Some((style.foreground(), style.background())),
                custom.custom_rgb()
            );
        })
        .unwrap();
        let saved = Settings::read();
        assert!(saved.appearance == mode);
        assert_eq!(saved.scheme, custom);
    }
    cx.simulate_window_resize(window, size(px(1280.), px(800.)));
    cx.run_until_parked();
    for key in ["alt", "right", "right"] {
        press(cx, key);
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let bottom = win.find("shortcut-Ctrl+Alt+K").bounds();
        let popup = win.find("popup-menu").bounds();
        assert!(popup.contains(&bottom.center()));
        assert!(
            bottom.bottom() <= popup.bottom() && popup.bottom() <= win.viewport_size().height,
            "{bottom:?} {popup:?}"
        );
        assert!(popup.size.height > px(400.), "{popup:?}");
    })
    .unwrap();
    press(cx, "escape");
    for &(width, scale) in FOOTER_SIZES {
        cx.simulate_window_scale_factor_change(window, scale);
        cx.simulate_window_resize(window, size(px(width), px(480.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let bar = win.find("function-keys").bounds();
            let gap = win.rem_size() * if width <= 560. { 0.25 } else { 0.5 };
            let expected = (bar.size.width - gap * 8.) / 7.;
            let mut last = bar.left();
            let mut first_layout = None;
            for item in Bars::default().entries(Bar::Bottom) {
                let button = win.find(item.label());
                let bounds = button.bounds();
                let name = button.label().unwrap();
                let icon = win
                    .find(SharedString::from(format!("footer-icon-{}", item.label())))
                    .bounds();
                assert!(icon.left() >= bounds.left() && icon.right() <= bounds.right());
                let text =
                    win.try_find(SharedString::from(format!("footer-title-{}", item.label())));
                let badge = win.try_find(SharedString::from(format!(
                    "footer-shortcut-{}",
                    item.shortcut(false)
                )));
                assert_eq!(badge.is_some(), width > 336., "{width} {name}");
                let layout = (text.is_some(), badge.is_some());
                assert_eq!(
                    *first_layout.get_or_insert(layout),
                    layout,
                    "{width} {name}"
                );
                if width >= 1600. || width <= 560. {
                    assert_eq!(text.is_some(), width >= 1600., "{width} {name}");
                }
                if let Some(text) = text {
                    let text = text.bounds();
                    assert!(
                        text.size.width > px(0.)
                            && text.left() >= icon.right()
                            && text.right() <= bounds.right(),
                        "{width} {name} {text:?} {bounds:?}"
                    );
                    if let Some(badge) = &badge {
                        assert!(text.right() <= badge.bounds().left(), "{width} {name}");
                    }
                    assert!(text.size.height < bounds.size.height);
                }
                if let Some(badge) = badge {
                    let badge = badge.bounds();
                    assert!(
                        badge.left() >= icon.right() && badge.right() <= bounds.right(),
                        "{badge:?} {icon:?}"
                    );
                    assert!(badge.size.width >= win.rem_size() * 1.5);
                }
                assert!(!name.ends_with('…') && !name.ends_with("..."), "{name}");
                assert!((bounds.left() - last - gap).abs() <= px(1.), "{name}");
                if width >= 760. {
                    assert!(
                        (bounds.size.width - expected).abs() <= px(1.),
                        "{width} {name} {bounds:?}"
                    );
                }
                last = bounds.right();
            }
            assert!(
                (bar.right() - last - gap).abs() <= px(1.),
                "width {width}, bar {bar:?}, last {last:?}, gap {gap:?}"
            );
        })
        .unwrap();
    }
    press(cx, "f10");
    press(cx, "right");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let edge = win.find("shortcut-F2").bounds().right();
        for key in [
            "shortcut-F3",
            "shortcut-F4",
            "shortcut-F5",
            "shortcut-F6",
            "shortcut-F7",
            "shortcut-F8",
        ] {
            let badge = win.find(key);
            assert!(badge.visible());
            assert!((edge - badge.bounds().right()).abs() <= px(1.), "{key}");
        }
    })
    .unwrap();
    press(cx, "escape");
    cx.update(|cx| {
        w.update(cx, |w, _| {
            let mut files = w.settings.bars.menu(1);
            files[0].hidden = true;
            files.swap(1, 2);
            w.settings.bars.set_menu(1, files);
        })
    });
    press(cx, "f10");
    press(cx, "right");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("shortcut-F2").is_none());
        assert!(win.find("shortcut-F4").bounds().top() < win.find("shortcut-F3").bounds().top());
    })
    .unwrap();
    press(cx, "escape");
    for (key, expected) in [
        ("alt", Some(0)),
        ("right", Some(1)),
        ("left", Some(0)),
        ("left", Some(MENUS.len() - 1)),
        ("escape", None),
        ("f10", Some(0)),
        ("escape", None),
    ] {
        press(cx, key);
        cx.update(|cx| {
            assert_eq!(
                w.read(cx).menus.popup.as_ref().map(|p| p.index),
                expected,
                "{key}"
            )
        });
    }
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            let first = w.active;
            let stored = w.tab_options(first);
            w.perform(Item::Hidden, win, cx);
            w.keyboard_tab(Item::New, win, cx);
            assert_ne!(w.active, first);
            assert!(w.tab_options(w.active) == stored);
            assert_ne!(w.tab_options(first).show_hidden, stored.show_hidden);
            w.settings
                .edit_panes(None, |o| o.status_bar = !stored.status_bar);
            w.perform(Item::Brief, win, cx);
            w.publish_settings(w.settings.clone(), cx);
            assert!(w.active_pane(cx).brief());
            assert!(!w.files[&first].pane.read(cx).brief());
            assert_ne!(w.tab_options(first).status_bar, stored.status_bar);
            w.select_tab(first, win, cx);
            w.perform(Item::ResetTab, win, cx);
            assert_eq!(w.tab_options(first).show_hidden, stored.show_hidden);
        });
    })
    .unwrap();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.settings.bars.vertical = true;
            w.keyboard_tab(Item::Columns, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let ids = w.read(cx).layout.panes();
        let tools = win.find("side-tools").bounds();
        let first = win.find(("pane", ids[0])).bounds();
        let second = win.find(("pane", ids[1])).bounds();
        assert!(
            first.right() <= tools.left() && tools.right() <= second.left(),
            "{first:?} {tools:?} {second:?}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn file_design_menu_follows_the_tab_and_can_return_to_the_pane_default(
    cx: &mut TestAppContext,
) {
    crate::tests::use_window_menu(cx);
    use itinavis_files_ui::{FileDesign, FileLayout};

    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1200.), px(750.)));
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();

    let choose = |cx: &mut TestAppContext, down| {
        // Other tests change the process locale. Navigate by menu order so a
        // translated caption moving under the pointer cannot switch the menu.
        let before_view = cx.update(|cx| {
            let bars = &workspace.read(cx).settings.bars;
            MENUS
                .iter()
                .enumerate()
                .take_while(|(_, menu)| menu.id != "view-menu")
                .filter(|(index, _)| bars.has_menu_button(*index))
                .count()
        });
        for key in std::iter::once("f10")
            .chain(std::iter::repeat_n("right", before_view))
            .chain(["down", "enter"])
            .chain(std::iter::repeat_n("down", down))
            .chain(["enter"])
        {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.press(key, cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
    };
    choose(cx, 1);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("popup-menu").is_none());
        workspace.update(cx, |w, cx| {
            assert!(w.focus.is_focused(win));
            assert_eq!(
                w.active_pane(cx).design_override(),
                Some(FileDesign::Explorer)
            );
            w.update_pane(cx, |p, cx| p.set_layout(FileLayout::Gallery, cx));
            w.create_tab(0, None, win, cx);
            assert_eq!(w.active_pane(cx).design(), FileDesign::Explorer);
            assert_eq!(w.active_pane(cx).layout(), FileLayout::Gallery);
            w.close_tab(w.active, win, cx);
            assert_eq!(w.active, 0);
        });
    })
    .unwrap();
    cx.run_until_parked();
    for (shortcut, group_count) in [("ctrl-alt-t", 1), ("ctrl-shift-t", 2)] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(shortcut, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let w = workspace.read(cx);
            assert_ne!(w.active, 0);
            assert_eq!(w.groups.len(), group_count);
            assert!(w.closed.is_empty());
            assert_eq!(w.active_pane(cx).design(), FileDesign::Explorer);
            assert_eq!(w.active_pane(cx).layout(), FileLayout::Gallery);
        });
    }
    choose(cx, 2);
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.active_pane(cx).design(), FileDesign::Finder);
        assert_eq!(w.files[&0].pane.read(cx).design(), FileDesign::Explorer);
        assert_eq!(w.settings.options.design, FileDesign::Classic);
        assert!(w.reason(Item::ResetTab, cx).is_none());
    });
    choose(cx, FileDesign::ALL.len());
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            assert_eq!(w.active_pane(cx).design_override(), None);
            let mut next = w.settings.clone();
            next.edit_panes(None, |p| p.design = FileDesign::Finder);
            w.publish_settings(next, cx);
            assert_eq!(w.active_pane(cx).design(), FileDesign::Finder);
            w.select_tab(0, win, cx);
            assert_eq!(w.active_pane(cx).design(), FileDesign::Explorer);
            w.perform(Item::ResetTab, win, cx);
            assert_eq!(w.active_pane(cx).design(), FileDesign::Finder);
            w.files.get_mut(&0).unwrap().terminal_tab = true;
            assert_eq!(w.reason(Item::Design, cx), Some("menu.requires.pane"));
            w.files.get_mut(&0).unwrap().terminal_tab = false;
        });
    })
    .unwrap();
}

#[gpui_kit::test]
async fn selection_submenu_keeps_custom_order_and_returns_focus(cx: &mut TestAppContext) {
    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    for name in ["one.txt", "two.txt"] {
        std::fs::write(temp.path().join(name), "").unwrap();
    }
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let mut settings = Settings::read();
    let index = MENUS.iter().position(|m| m.id == "select-menu").unwrap();
    let mut rows = settings.bars.menu(index);
    rows.iter_mut()
        .find(|r| r.item() == Some(Item::Mark))
        .unwrap()
        .hidden = true;
    let all = rows
        .iter()
        .position(|r| r.item() == Some(Item::All))
        .unwrap();
    rows.swap(0, all);
    settings.bars.set_menu(index, rows);
    settings.save().unwrap();
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1280.), px(800.)));
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    // Edit ends with Selection and Search. Enter should run the first visible command.
    for key in ["f10", "right", "up", "up", "right"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("shortcut-Insert").is_none());
        let all = win.find("shortcut-Ctrl+A").bounds();
        assert!(win.find("submenu").bounds().contains(&all.center()));
        assert!(all.top() < win.find("shortcut-Shift+Space").bounds().top());
        assert!(
            workspace
                .read(cx)
                .active_pane(cx)
                .selected_items()
                .is_empty()
        );
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let w = workspace.read(cx);
        assert_eq!(w.active_pane(cx).selected_items().len(), 2);
        assert!(win.try_find("popup-menu").is_none());
        assert!(w.focus.is_focused(win));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn file_new_tab_submenu_opens_beside_file_in_the_last_active_pane(cx: &mut TestAppContext) {
    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1280.), px(800.)));
    cx.run_until_parked();
    let (left, right) = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                let left = w.active;
                w.keyboard_tab(Item::Columns, win, cx);
                (left, w.active)
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("files-menu", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let parent = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let parent = win.find("popup-menu").bounds();
            win.within("popup-menu").hover(0usize, cx);
            parent
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let child = win.find("submenu").bounds();
        assert!(child.left() >= parent.right(), "{parent:?} {child:?}");
        assert!((child.top() - parent.top()).abs() < win.rem_size());
        assert!(w.read(cx).tab_popup.is_none());
        assert!(!win.has_active_dialog(cx));
        win.click(("tabs.new_tab.files", right), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        assert!(win.try_find("popup-menu").is_none());
        let state = w.read(cx);
        assert!(state.menus.popup.is_none());
        assert!(state.focus.is_focused(win));
        assert_eq!(state.groups.len(), 2);
        assert_eq!(state.groups[&state.group(left)].tabs, [left]);
        assert_eq!(
            state.groups[&state.group(right)].tabs,
            [right, state.active]
        );
        assert_ne!(state.active, right);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn saving_and_previewing_a_command_require_separate_confirmation(cx: &mut TestAppContext) {
    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1060.), px(700.)));
    cx.run_until_parked();
    let actions = |cx: &mut TestAppContext, keys: &[&'static str]| {
        for &key in keys {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                match key {
                    "tools-menu" | "launcher-name" | "launcher-command" | "ok" | "cancel" => {
                        win.click(key, cx)
                    }
                    s if s.starts_with('=') => win.input(&s[1..], cx),
                    _ => win.press(key, cx),
                }
            })
            .unwrap();
            cx.background_executor
                .advance_clock(std::time::Duration::from_millis(330));
            cx.run_until_parked();
        }
    };
    actions(
        cx,
        &[
            "tools-menu",
            "up",
            "enter",
            "launcher-name",
            "=Родитель",
            "launcher-command",
            "=cd ..",
            "ok",
        ],
    );
    let settings = Settings::read();
    assert_eq!(settings.bars.commands.len(), 1);
    assert_eq!(settings.bars.commands[0].name, "Родитель");
    actions(cx, &["tools-menu", "up", "enter", "cancel"]);
    cx.update(|cx| assert_eq!(w.read(cx).active_pane(cx).folder().path, temp.path()));
    actions(cx, &["tools-menu", "up", "enter", "ok"]);
    cx.update(|cx| {
        assert_eq!(
            w.read(cx).active_pane(cx).folder().path,
            temp.path().parent().unwrap()
        )
    });
}
