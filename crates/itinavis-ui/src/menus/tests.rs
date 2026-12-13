use super::{Bar, Bars, Item};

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
    let mut bars = Bars::default();
    let before = bars.entries(Bar::Bottom).to_owned();
    bars.edit(Bar::Top, Item::Quick, None);
    assert!(!bars.entries(Bar::Top).contains(&Item::Quick));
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
    AppContext, Capslock, Modifiers, ModifiersChangedEvent, TestAppContext, px, size,
    test::TestWindowExt,
};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

#[gpui_kit::test]
async fn keyboard_menus_restore_focus_and_temporary_settings_follow_one_tab(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let mut settings = Settings::read();
    settings.language = "ru";
    settings.configured = true;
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
    cx.simulate_window_resize(window, size(px(760.), px(480.)));
    cx.run_until_parked();
    let press = |cx: &mut TestAppContext, key: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if key == "alt" {
                for alt in [true, false] {
                    win.dispatch_event(
                        gpui_kit::PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                            modifiers: Modifiers {
                                alt,
                                ..Default::default()
                            },
                            capslock: Capslock { on: false },
                        }),
                        cx,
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
        for (_, id, _) in super::MENUS {
            assert!(win.find(*id).visible(), "{id}");
            assert!(
                win.find(*id).bounds().right() <= win.viewport_size().width,
                "{id}"
            );
        }
    })
    .unwrap();
    for width in [1400., 1060., 760.] {
        cx.simulate_window_resize(window, size(px(width), px(480.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let bar = win.find("function-keys").bounds();
            let gap = win.rem_size() * 0.5;
            let expected = (bar.size.width - gap * 8.) / 7.;
            let mut last = bar.left();
            for item in Bars::default().entries(Bar::Bottom) {
                let button = win.find(item.label());
                let bounds = button.bounds();
                let name = button.label().unwrap();
                assert!(!name.ends_with('…') && !name.ends_with("..."), "{name}");
                assert!((bounds.left() - last - gap).abs() <= px(1.), "{name}");
                assert!((bounds.size.width - expected).abs() <= px(1.), "{name}");
                last = bounds.right();
            }
            assert!((bar.right() - last - gap).abs() <= px(1.));
        })
        .unwrap();
    }
    press(cx, "f10");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let edge = win.find("shortcut-F2").bounds().right();
        for key in ["shortcut-F3", "shortcut-Alt+Enter", "shortcut-F4"] {
            let badge = win.find(key);
            assert!(badge.visible());
            assert!((edge - badge.bounds().right()).abs() <= px(1.), "{key}");
        }
    })
    .unwrap();
    press(cx, "escape");
    for (key, expected) in [
        ("alt", Some(0)),
        ("right", Some(1)),
        ("left", Some(0)),
        ("left", Some(7)),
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
            w.perform(Item::New, win, cx);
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
            w.perform(Item::Columns, win, cx);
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
async fn saving_and_previewing_a_command_require_separate_confirmation(cx: &mut TestAppContext) {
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
                    "launch-menu" | "launcher-name" | "launcher-command" | "ok" | "cancel" => {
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
            "launch-menu",
            "down",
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
    actions(
        cx,
        &["launch-menu", "down", "down", "down", "enter", "cancel"],
    );
    cx.update(|cx| assert_eq!(w.read(cx).active_pane(cx).folder().path, temp.path()));
    actions(cx, &["launch-menu", "down", "down", "down", "enter", "ok"]);
    cx.update(|cx| {
        assert_eq!(
            w.read(cx).active_pane(cx).folder().path,
            temp.path().parent().unwrap()
        )
    });
}
