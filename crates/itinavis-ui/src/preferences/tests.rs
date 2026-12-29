use crate::{Settings, Workspace, bind_keys, settings::config_file};
use gpui_kit::component::ActiveTheme;
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis::label;
use itinavis_files::{LocalFiles, Location};
use itinavis_files_ui::{FileDesign, FileLayout};
use std::sync::Arc;

async fn open_terminal_settings(
    cx: &mut TestAppContext,
    path: &std::path::Path,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<Workspace>) {
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: path.into(),
    };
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
    cx.simulate_window_resize(window, size(px(1300.), px(980.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| win.press("ctrl-,", cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("settings.sections.terminal", cx);
        win.render_frame(cx);
    })
    .unwrap();
    (window, workspace)
}

#[gpui_kit::test]
async fn automatic_update_checks_apply_cancel_and_reset(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (window, workspace) = open_terminal_settings(cx, dir.path()).await;
    cx.update_window(window, |_, win, cx| {
        win.click("settings.general", cx);
        win.render_frame(cx);
        let id = "settings.automatic_update_checks";
        assert_eq!(win.find(id).checked(), Some(true));
        win.click(id, cx);
        win.render_frame(cx);
        assert!(workspace.read(cx).settings.automatic_update_checks);
        win.click("apply", cx);
        win.render_frame(cx);
        assert!(!workspace.read(cx).settings.automatic_update_checks);
        assert!(!Settings::read().automatic_update_checks);
        win.click("reset-section", cx);
        win.render_frame(cx);
        assert_eq!(win.find(id).checked(), Some(true));
        win.press("escape", cx);
        assert!(!Settings::read().automatic_update_checks);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn settings_search_highlights_encodings_and_text_controls(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (window, _) = open_terminal_settings(cx, temp.path()).await;
    cx.update_window(window, |_, win, cx| {
        win.click("settings.sections.files", cx);
        win.render_frame(cx);
        win.click("settings-search", cx);
        win.input("kOi8-R", cx);
        win.render_frame(cx);
        assert!(win.find("setting-match-KOI8-R").visible());
        assert!(win.find("KOI8-R").visible());
        assert!(win.try_find("KOI8-U").is_none());
        win.within("settings-search").click("clean", cx);
        win.render_frame(cx);
        win.click("settings-search", cx);
        win.input(&label("editor.appearance.ligatures"), cx);
        win.render_frame(cx);
        for page in ["editor.appearance.title", "settings.sections.files"] {
            win.click(page, cx);
            win.render_frame(cx);
            assert!(
                win.find("setting-match-editor.appearance.ligatures")
                    .visible()
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
async fn editor_appearance_preview_reset_apply_and_cancel(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (window, w) = open_terminal_settings(cx, dir.path()).await;
    cx.update_window(window, |_, win, cx| {
        win.click("editor.appearance.title", cx);
        win.render_frame(cx);
        let original = w.read(cx).settings.editor.clone();
        assert!(win.find("editor-code-sample").visible());
        // The headless shaper has no ligatures. The hidden preference must
        // survive both an attempted click and applying unrelated changes.
        assert_eq!(
            win.find("editor.appearance.ligatures").disabled(),
            Some(true)
        );
        assert_eq!(
            win.find("editor.appearance.ligatures").checked(),
            Some(false)
        );
        win.click("editor.appearance.ligatures", cx);
        win.click("terminal.design.italic", cx);
        win.render_frame(cx);
        assert_eq!(w.read(cx).settings.editor, original);
        win.click("reset-section", cx);
        win.render_frame(cx);
        assert_eq!(win.find("terminal.design.italic").checked(), Some(false));
        win.click("terminal.design.italic", cx);
        win.click("editor.appearance.ligatures", cx);
        win.click("apply", cx);
        win.render_frame(cx);
        assert!(w.read(cx).settings.editor.italic);
        assert_eq!(w.read(cx).settings.editor.ligatures, original.ligatures);
        assert_eq!(Settings::read().editor, w.read(cx).settings.editor);
        win.click("settings.sections.files", cx);
        win.render_frame(cx);
        assert!(win.find("viewer-font").visible());
        assert_eq!(
            win.find("editor.appearance.ligatures").disabled(),
            Some(true)
        );
        assert_eq!(
            win.find("editor.appearance.ligatures").checked(),
            Some(false)
        );
        win.click("editor.appearance.ligatures", cx);
        win.click("cancel", cx);
        assert!(w.read(cx).settings.viewers.ligatures);
        assert!(!w.read(cx).settings.terminal_style.options.ligatures);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn terminal_font_settings_search_and_styles_respect_apply_and_cancel(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let (window, workspace) = open_terminal_settings(cx, temp.path()).await;
    cx.simulate_window_resize(window, size(px(800.), px(630.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("settings-search", cx);
        win.input(&label("terminal.design.font").to_uppercase(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        for filtered in [true, false] {
            win.render_frame(cx);
            let section = win.find("settings.sections.terminal");
            let group = win.find("settings.sections.workspace");
            assert!(section.visible() && group.visible());
            assert!(section.bounds().top() >= group.bounds().bottom());
            assert_eq!(section.checked(), Some(true));
            assert_eq!(win.find("terminal.design.font").checked(), Some(true));
            assert!(win.find("design-family").visible());
            assert_eq!(win.try_find("settings.general").is_none(), filtered);
            if filtered {
                win.press("secondary-a", cx);
                win.press("backspace", cx);
            }
        }
    })
    .unwrap();
    cx.simulate_window_resize(window, size(px(1300.), px(980.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let before = workspace.read(cx).settings.terminal_style.clone();
        win.click("terminal.design.italic", cx);
        for _ in 0..64 {
            win.press("tab", cx);
            if win.find("terminal.design.underline").focused() == Some(true) {
                break;
            }
        }
        assert_eq!(win.find("terminal.design.underline").focused(), Some(true));
        win.press("space", cx);
        win.click("terminal.design.strike", cx);
        win.click("terminal.design.smooth", cx);
        win.render_frame(cx);
        for id in [
            "terminal.design.italic",
            "terminal.design.underline",
            "terminal.design.strike",
        ] {
            let button = win.find(id);
            assert_eq!(button.label(), Some(label(id).as_str()));
            assert_eq!(button.checked(), Some(true));
        }
        assert_eq!(workspace.read(cx).settings.terminal_style, before);
        win.click("apply", cx);
        win.render_frame(cx);
        let mut expected = before;
        expected.face.italic = true;
        expected.face.underline = true;
        expected.face.strike = true;
        expected.options.smooth = false;
        assert_eq!(workspace.read(cx).settings.terminal_style, expected);
        assert_eq!(Settings::read().terminal_style, expected);
        win.click("terminal.design.italic", cx);
        win.click("cancel", cx);
        win.render_frame(cx);
        assert_eq!(workspace.read(cx).settings.terminal_style, expected);
        assert_eq!(Settings::read().terminal_style, expected);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn ssh_defaults_apply_only_after_confirmation(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (window, workspace) = open_terminal_settings(cx, temp.path()).await;
    cx.update_window(window, |_, win, cx| {
        win.click("ssh.sidebar.manager", cx);
        win.render_frame(cx);
        for (field, value) in [
            ("ssh.defaults.user", "deploy"),
            ("ssh.defaults.key", "my key"),
        ] {
            win.click(field, cx);
            win.input(value, cx);
        }
        assert!(workspace.read(cx).settings.default_ssh_user.is_empty());
        win.click("apply", cx);
        win.render_frame(cx);
        let saved = Settings::read();
        assert_eq!(saved.default_ssh_user, "deploy");
        assert_eq!(saved.default_ssh_key, "my key");
        assert!(crate::remote::validate_ssh_defaults("deploy", "id.pub").is_err());
        assert!(
            crate::remote::validate_ssh_defaults("deploy", "-----BEGIN OPENSSH PRIVATE KEY-----")
                .is_err()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn terminal_encoding_menu_saves_ibm866_and_restores_defaults(cx: &mut TestAppContext) {
    use crate::terminal::encoding::{self, Encoding};
    let temp = tempfile::tempdir().unwrap();
    let (window, workspace) = open_terminal_settings(cx, temp.path()).await;
    cx.update_window(window, |_, win, cx| {
        for id in [
            "terminal.encoding.title",
            "terminal.encoding.none",
            Encoding::Dos866.name(),
            "apply",
        ] {
            win.click(id, cx);
            win.render_frame(cx);
        }
        let saved = Settings::read().terminal_encodings;
        assert_eq!(saved, [Encoding::Dos866].into());
        assert_eq!(workspace.read(cx).settings.terminal_encodings, saved);
        assert_eq!(
            Encoding::Utf8.choices(&saved).collect::<Vec<_>>(),
            [Encoding::Utf8, Encoding::Dos866]
        );
        win.click("terminal.encoding.reset", cx);
        win.render_frame(cx);
        win.click("ok", cx);
        assert_eq!(Settings::read().terminal_encodings, encoding::defaults());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn terminal_sound_and_scroll_speed_can_be_changed_and_reset(cx: &mut TestAppContext) {
    use crate::{
        terminal::{Bell, ScrollSpeed},
        transfer::SIGNAL_COUNT,
    };
    use gpui_kit::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
    let temp = tempfile::tempdir().unwrap();
    let (window, workspace) = open_terminal_settings(cx, temp.path()).await;
    cx.update_window(window, |_, win, cx| {
        win.click("terminal.design.font", cx);
        win.render_frame(cx);
        win.click("terminal.font_size.title", cx);
        win.press(crate::tests::SELECT_ALL_TEXT, cx);
        win.input("23", cx);
        win.press("up", cx);
        win.render_frame(cx);
        win.click("terminal.design.behavior", cx);
        win.render_frame(cx);
        let before = SIGNAL_COUNT.get();
        win.click("terminal.options.test", cx);
        assert_eq!(SIGNAL_COUNT.get(), before + 1);
        win.click("terminal.options.test", cx);
        assert_eq!(SIGNAL_COUNT.get(), before + 2);
        win.click("terminal.options.alerts", cx);
        win.render_frame(cx);
        assert_eq!(win.find("terminal.options.test").disabled(), Some(true));
        assert!(win.try_find("scroll-speed-thumb").is_none());
        win.click("terminal.options.manual", cx);
        win.render_frame(cx);
        let thumb = win.find("scroll-speed-thumb").bounds().center();
        let center = win.find("slider-bar-container").bounds().center();
        assert!(thumb.x < center.x);
        win.drag(thumb, center, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let thumb = win.find("scroll-speed-thumb").bounds().center();
        let slider = win.find("slider-bar-container").bounds();
        assert!((thumb.x - slider.center().x).abs() < px(1.));
        // A fast drag can reach mouse-up without an intervening move.
        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: thumb,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: slider.top_right(),
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.press("left", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("apply", cx);
        assert!(workspace.read(cx).settings.terminal_bell == Bell::Off);
        assert!(Settings::read().terminal_bell == Bell::Off);
        assert_eq!(Settings::read().terminal_font_size, 24);
        assert_eq!(
            Settings::read().terminal_scroll_speed,
            ScrollSpeed::Percent(299)
        );
        win.render_frame(cx);
        win.click("terminal.options.system", cx);
        win.render_frame(cx);
        assert!(win.try_find("scroll-speed-thumb").is_none());
        win.click("terminal.design.title", cx);
        win.render_frame(cx);
        win.click("terminal.font_size.restore", cx);
        win.render_frame(cx);
        assert!(win.try_find("scroll-speed-thumb").is_none());
        win.click("apply", cx);
        assert_eq!(Settings::read().terminal_scroll_speed, ScrollSpeed::System);
        assert_eq!(
            Settings::read().terminal_font_size,
            Settings::default().terminal_font_size
        );
        win.render_frame(cx);
        win.click("terminal.design.behavior", cx);
        win.render_frame(cx);
        win.click("terminal.options.manual", cx);
        win.render_frame(cx);
        win.click("terminal.design.title", cx);
        win.render_frame(cx);
        win.click("terminal.font_size.title", cx);
        win.press("down", cx);
        win.render_frame(cx);
        win.click("reset-section", cx);
        win.render_frame(cx);
        win.click("ok", cx);
        assert!(Settings::read().terminal_bell == Bell::Audio);
        assert_eq!(
            Settings::read().terminal_font_size,
            Settings::default().terminal_font_size
        );
        assert_eq!(Settings::read().terminal_scroll_speed, ScrollSpeed::System);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn portable_settings_are_staged_and_cancelled_or_applied_with_plugins(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let export = temp.path().join("settings.json");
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
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(920.), px(660.)));
    let action = |cx: &mut TestAppContext, id: &'static str| {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match id {
                "ctrl-," | "enter" => win.press(id, cx),
                "confirm-parts" => win.dispatch_action(
                    Box::new(gpui_kit::component::dialog::Confirm { secondary: false }),
                    cx,
                ),
                _ => {
                    assert!(win.find(id).visible(), "{id}");
                    win.click(id, cx);
                }
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    let original = cx.update(|cx| workspace.read(cx).settings.options.compact);
    action(cx, "ctrl-,");
    let catalog = config_file("ssh-profiles.json").unwrap();
    let fixture = serde_json::json!({
        "version":1, "groups":["Office"], "recent":[1], "alphabetic":false, "defaults":{},
        "profiles":[{"id":1, "name":"Test", "group":"Office", "favorite":true,
            "host":"example.test","user":"demo","port":22,"private_key":"/local/key","prefs":{}}]
    });
    std::fs::write(&catalog, serde_json::to_vec(&fixture).unwrap()).unwrap();
    action(cx, "settings-export");
    action(cx, "confirm-parts");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| Some(export.clone()));
    cx.run_until_parked();
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&export).unwrap()).unwrap();
    assert_eq!(json["format"], "itinavis-preferences-v2");
    assert!(json["plugins"]["values"].is_object());
    assert!(json["plugins"]["excluded"].is_array());
    assert!(json["preferences"]["startup_profile"].is_null());
    assert_eq!(json["servers"]["profiles"][0]["host"], "example.test");
    assert_eq!(json["servers"]["profiles"][0]["private_key"], "");
    assert!(json.get("keys").is_none());
    std::fs::remove_file(&catalog).unwrap();
    let servers_only = temp.path().join("servers.json");
    action(cx, "settings-export");
    // Enter toggles the focused Select all checkbox without exporting anything.
    action(cx, "enter");
    assert!(!cx.did_prompt_for_new_path());
    action(cx, "settings.backup.sections.servers");
    action(cx, "confirm-parts");
    cx.simulate_new_path_selection(|_| Some(servers_only.clone()));
    cx.run_until_parked();
    let subset: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&servers_only).unwrap()).unwrap();
    assert!(subset.get("servers").is_some());
    for key in ["preferences", "plugins", "installed", "keys"] {
        assert!(subset.get(key).is_none());
    }
    json["preferences"]["options"]["compact"] = (!original).into();
    let external = cx.update(|cx| workspace.read(cx).settings.viewers.external);
    json["preferences"]["viewers"]["external"] = (!external).into();
    std::fs::write(&export, serde_json::to_vec(&json).unwrap()).unwrap();
    for finish in ["cancel", "ok"] {
        if finish == "ok" {
            action(cx, "ctrl-,");
        }
        action(cx, "settings-import");
        cx.simulate_path_prompt_response(|_| Some(vec![export.clone()]));
        action(cx, "confirm-parts");
        assert!(!catalog.exists());
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("settings-notice").visible());
        })
        .unwrap();
        assert_eq!(
            cx.update(|cx| workspace.read(cx).settings.options.compact),
            original
        );
        action(cx, finish);
        assert_eq!(catalog.exists(), finish == "ok");
    }
    let imported: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&catalog).unwrap()).unwrap();
    assert_eq!(imported["profiles"][0]["name"], "Test");
    assert_eq!(imported["profiles"][0]["favorite"], true);
    assert_eq!(imported["groups"][0], "Office");
    let saved = Settings::read();
    assert_eq!(saved.options.compact, !original);
    assert_eq!(saved.viewers.external, external);
}

#[gpui_kit::test]
async fn plugin_details_and_workspace_visibility_are_independent(cx: &mut TestAppContext) {
    use gpui_kit::SharedString;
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
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1400.), px(1080.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| w.show_plugins(win, cx));
        win.render_frame(cx);
        let entries = itinavis_plugins::registry().entries();
        assert!(win.try_find("settings.sections.extensions").is_none());
        assert!(win.try_find("plugins.options").is_none());
        win.click("plugins.status", cx);
        win.render_frame(cx);
        assert!(win.find("plugins-page").visible());
        assert!(win.try_find("plugin-configure-files").is_none());
        let child_id = |id: &str| SharedString::from(format!("settings-plugin-{id}"));
        assert!(
            entries
                .iter()
                .all(|e| win.try_find(child_id(&e.id)).is_none())
        );
        if !entries
            .iter()
            .any(|e| e.enabled && !e.settings().is_empty())
        {
            assert!(win.try_find("settings-toggle-plugins").is_none());
            return;
        }
        win.click("settings-toggle-plugins", cx);
        win.render_frame(cx);
        assert!(win.find("plugins-page").visible());
        assert!(win.try_find("plugins.options").is_none());
        for entry in entries {
            assert_eq!(
                win.try_find(child_id(&entry.id)).is_some(),
                entry.enabled && !entry.settings().is_empty(),
                "Unexpected navigation state for {}",
                entry.id
            );
        }
        let entry = entries
            .iter()
            .find(|e| win.try_find(child_id(&e.id)).is_some_and(|el| el.visible()))
            .unwrap();
        let child = child_id(&entry.id);
        win.click("settings-toggle-plugins", cx);
        win.render_frame(cx);
        assert!(win.try_find(child.clone()).is_none());
        win.click("settings-toggle-plugins", cx);
        win.render_frame(cx);
        win.click(child.clone(), cx);
        win.render_frame(cx);
        assert_eq!(win.find(child).checked(), Some(true));
        assert_eq!(win.find("plugins.status").checked(), Some(false));
        assert!(win.find("plugin-options-page").visible());
        assert!(win.find("plugin-chooser").visible());
        for other in entries {
            let row = SharedString::from(format!("plugin-row-{}", other.id));
            assert_eq!(win.try_find(row).is_some(), entry.id == other.id);
        }
        win.click("plugins-back", cx);
        win.render_frame(cx);
        assert!(win.find("plugins-page").visible());
        assert_eq!(win.find("plugins.status").checked(), Some(true));
    })
    .unwrap();
    for action in [
        "toolbar.title",
        "settings.toolbars.command",
        "settings.toolbars.rail",
        "ok",
    ] {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(action, cx);
        })
        .unwrap();
    }
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("workspace-rail").is_none());
        assert!(win.try_find("command-footer").is_none());
        assert!(workspace.read(cx).settings.buttons);
        let stored = Settings::read();
        assert!(!stored.command && !stored.bars.rail);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn mac_settings_fit_below_the_title_bar_on_open_and_resize(cx: &mut TestAppContext) {
    use gpui_kit::{OperatingSystem, PlatformInfo, PlatformTarget, component::TITLE_BAR_HEIGHT};
    cx.set_platform_info(PlatformInfo {
        os: OperatingSystem::Mac,
        target: PlatformTarget::Native,
    });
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
    let resize = |cx: &mut TestAppContext, width, height| {
        cx.simulate_window_resize(window, size(px(width), px(height)));
        cx.run_until_parked();
    };
    let check = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let frame = win.find("surface").bounds();
            assert!(frame.top() > TITLE_BAR_HEIGHT, "{frame:?}");
            assert!(frame.bottom() < win.viewport_size().height, "{frame:?}");
            for id in ["settings-search", "cancel", "apply", "ok"] {
                let control = win.find(id);
                assert!(
                    control.visible() && frame.contains(&control.bounds().center()),
                    "{id}"
                );
            }
        })
        .unwrap();
    };
    for (width, height) in [(1200., 820.), (760., 480.)] {
        resize(cx, width, height);
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| w.settings_page(super::Section::Tabs, win, cx));
        })
        .unwrap();
        check(cx);
        resize(cx, 760., 480.);
        check(cx);
        resize(cx, 1200., 820.);
        check(cx);
        cx.update_window(window, |_, win, cx| win.click("cancel", cx))
            .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn compact_settings_keep_sections_listing_and_startup_controls_reachable(
    cx: &mut TestAppContext,
) {
    use super::Section;
    use gpui_kit::{App, ElementId, ScrollDelta, Window, point};

    fn check_page(win: &mut Window, cx: &mut App, ids: Vec<ElementId>) {
        let mut missing = ids.clone();
        for _ in 0..12 {
            win.render_frame(cx);
            let frame = win.find("surface").bounds();
            let mut anchors = Vec::new();
            for id in &ids {
                if let Some(control) = win.try_find(id.clone()).filter(|item| item.visible()) {
                    let bounds = control.bounds();
                    assert!(
                        bounds.left() >= frame.left() && bounds.right() <= frame.right(),
                        "{id:?} {bounds:?} outside {frame:?}"
                    );
                    missing.retain(|key| key != id);
                    anchors.push(id);
                }
            }
            if missing.is_empty() {
                return;
            }
            // A partially clipped last row can have its centre over the
            // fixed reset button. Scroll inside the list, as the user does.
            // Prefer a button to an editable input, which consumes wheel events.
            let Some(&anchor) = anchors
                .iter()
                .find(|&&id| (0..2usize).any(|i| id == &ElementId::from(("startup-browse", i))))
                .or_else(|| anchors.get(anchors.len() / 2))
            else {
                break;
            };
            win.scroll(
                anchor.clone(),
                ScrollDelta::Pixels(point(px(0.), px(-95.))),
                cx,
            );
        }
        panic!("Unreachable controls: {missing:?}");
    }

    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, _workspace) = cx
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
    cx.update_window(window, |_, win, cx| win.press("ctrl-,", cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for id in ["cancel", "apply", "ok", "reset-section", "settings-search"] {
            assert!(win.find(id).visible(), "{id}");
        }
        win.click("files.list", cx);
        win.render_frame(cx);
        for id in [
            "files.view.compact",
            "files.view.exact",
            "files.brackets",
            "settings.current",
            "settings.all",
        ] {
            assert!(win.find(id).visible(), "{id}");
        }
        let mut controls: Vec<ElementId> = [
            "files.view.compact",
            "files.view.exact",
            "files.brackets",
            "files.suffix_dir",
            "viewer-size-units",
            "startup.listing",
            "files.design",
            "settings.list.show_hidden",
            "settings.list.dim_hidden",
        ]
        .into_iter()
        .map(ElementId::from)
        .collect();
        if cfg!(windows) {
            controls.extend(["settings.list.show_system", "files.dot_files"].map(ElementId::from));
        }
        check_page(win, cx, controls);
        win.click("settings.sections.icons", cx);
        win.render_frame(cx);
        check_page(
            win,
            cx,
            [
                "icons.mode",
                "icons.sources.local",
                "icons.sources.network",
                "icons.sources.removable",
                "icons.size.list",
                "icons.size.tiles",
                "icons.shortcuts",
                "files.hidden_badge",
                "icons.system_badge",
                "icons.rules.bind",
                "icons.rules.folder",
            ]
            .map(ElementId::from)
            .to_vec(),
        );
        assert!(win.find("settings-search").visible());
        win.click("startup.view", cx);
        win.render_frame(cx);
        win.click("startup.open", cx);
        win.render_frame(cx);
        win.click("startup.pair", cx);
        win.render_frame(cx);
        let mut controls: Vec<ElementId> = [
            "startup.open",
            "startup.navigation_question",
            "settings.reset_layout",
        ]
        .into_iter()
        .map(ElementId::from)
        .collect();
        for index in 0..2usize {
            controls.push(("startup-browse", index).into());
            controls.push(("startup-path", index).into());
        }
        check_page(win, cx, controls);
        assert!(win.find("settings-search").visible());
        let sections = Section::GROUPS
            .into_iter()
            .flat_map(|(_, sections)| sections)
            .filter(|section| section.visible())
            .map(|section| ElementId::from(section.key()))
            .collect();
        check_page(win, cx, sections);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn settings_search_scope_apply_cancel_reset_and_failure(cx: &mut TestAppContext) {
    // Every workspace initializes the process-wide locale. Keep this live
    // language preview isolated from other tests opening windows in parallel.
    const CHILD: &str = "ITINAVIS_TEST_LANGUAGE_PREVIEW";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "preferences::tests::settings_search_scope_apply_cancel_reset_and_failure",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && log.contains("1 passed"),
            "{log}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let mut initial = Settings::read();
    initial.configured = true;
    initial.startup.dual = true;
    initial.save().unwrap();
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
    cx.simulate_window_resize(window, size(px(1200.), px(820.)));
    cx.run_until_parked();
    let actions = |cx: &mut TestAppContext, actions: &[&'static str]| {
        for &action in actions {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                match action {
                    "ctrl-," | "escape" => win.press(action, cx),
                    "find-hidden" => {
                        let query = if label("settings.list.show_hidden").contains("скрытые")
                        {
                            "СКРЫТЫЕ"
                        } else {
                            "HIDDEN"
                        };
                        win.input(query, cx);
                    }
                    id => {
                        assert!(
                            win.find(id).visible(),
                            "{id} {:?}, surface {:?}, viewport {:?}",
                            win.find(id).bounds(),
                            win.find("surface").bounds(),
                            win.viewport_size()
                        );
                        win.click(id, cx);
                    }
                }
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
    };
    let (other, locale) = if initial.language == "en" {
        ("settings.russian", "ru")
    } else {
        ("settings.english", "en")
    };
    actions(
        cx,
        &[
            "ctrl-,",
            "settings.language",
            other,
            "settings.theme",
            "theme.dark",
        ],
    );
    cx.update_window(window, |_, _, cx| {
        assert_eq!(&*gpui_kit::component::locale(), locale);
        assert!(cx.theme().is_dark());
        assert_eq!(workspace.read(cx).settings.language, initial.language);
        assert_eq!(Settings::read().language, initial.language);
    })
    .unwrap();
    actions(cx, &["cancel"]);
    cx.update_window(window, |_, win, cx| {
        assert_eq!(&*gpui_kit::component::locale(), initial.language);
        assert_eq!(
            cx.theme().is_dark(),
            initial.appearance.preview(win).is_dark()
        );
    })
    .unwrap();
    actions(cx, &["ctrl-,"]);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let bounds = win.find("surface").bounds();
        assert!(
            bounds.size.width > px(960.) && bounds.size.height > px(660.),
            "{bounds:?}"
        );
        assert!(bounds.right() <= win.viewport_size().width);
        assert!(bounds.bottom() <= win.viewport_size().height);
    })
    .unwrap();
    actions(cx, &["settings-search", "find-hidden"]);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("settings.list.show_hidden").visible());
        assert!(
            win.find("setting-match-settings.list.show_hidden")
                .visible()
        );
        assert!(win.try_find("files.view.compact").is_none());
        assert!(win.try_find("settings.selection").is_none());
        win.within("settings-search").click("clean", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("settings-search").value(), Some(""));
        assert!(win.find("settings.selection").visible());
    })
    .unwrap();
    actions(cx, &["settings-search", "find-hidden"]);
    actions(
        cx,
        &["settings.current", "settings.list.show_hidden", "apply"],
    );
    let saved = Settings::read();
    assert!(saved.options.show_hidden && saved.pane_options(1).show_hidden);
    assert!(!saved.pane_options(0).show_hidden);
    actions(cx, &["settings.list.show_hidden", "cancel"]);
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert!(!w.settings.pane_options(0).show_hidden);
        assert!(w.settings.pane_options(1).show_hidden);
    });
    actions(
        cx,
        &[
            "ctrl-,",
            "settings.selection",
            "settings.current",
            "font.monospace",
            "cancel",
        ],
    );
    assert!(!Settings::read().pane_options(0).selection.cursor.mono);
    actions(
        cx,
        &[
            "ctrl-,",
            "files.list",
            "files.design",
            "files.style.finder",
            "startup.listing",
            "files.view.gallery",
            "apply",
            "settings.current",
            "files.design",
            "files.style.explorer",
            "startup.listing",
            "files.view.large_icons",
            "ok",
        ],
    );
    let saved = Settings::read();
    assert_eq!(saved.options.design, FileDesign::Finder);
    assert_eq!(saved.pane_options(0).design, FileDesign::Explorer);
    assert_eq!(saved.columns.local.layout, FileLayout::Gallery);
    assert_eq!(saved.columns_for(0).remote.layout, FileLayout::LargeIcons);
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.active_pane(cx).design(), FileDesign::Explorer);
        assert_eq!(w.files[&1].pane.read(cx).design(), FileDesign::Finder);
        assert_eq!(w.active_pane(cx).layout(), FileLayout::LargeIcons);
        assert_eq!(w.files[&1].pane.read(cx).layout(), FileLayout::Gallery);
    });
    actions(
        cx,
        &[
            "ctrl-,",
            "settings.selection",
            "settings.current",
            "font.monospace",
            "apply",
            "files.list",
            "reset-section",
            "ok",
        ],
    );
    let saved = Settings::read();
    assert_eq!(saved.pane_options(0).design, FileDesign::Classic);
    assert_eq!(saved.pane_options(1).design, FileDesign::Finder);
    assert_eq!(saved.columns_for(0).local.layout, FileLayout::List);
    assert_eq!(saved.columns_for(1).local.layout, FileLayout::Gallery);
    assert!(saved.pane_options(0).show_hidden && saved.pane_options(0).selection.cursor.mono);
    assert!(!saved.pane_options(1).selection.cursor.mono);
    let (context_menu, system) = if cfg!(target_os = "macos") {
        (
            "settings.context_menu.mac_title",
            "settings.context_menu.macos",
        )
    } else {
        ("settings.context_menu.title", "settings.context_menu.shell")
    };
    actions(
        cx,
        &[
            "ctrl-,",
            "settings.sections.navigation",
            "navigation.parent_at_root",
            "settings.sections.drives",
            "settings.drives.always_root",
            "settings.sections.marking",
            context_menu,
            "settings.context_menu.app",
        ],
    );
    #[cfg(target_os = "macos")]
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("settings.context_menu.request").is_none());
    })
    .unwrap();
    actions(cx, &[context_menu, system]);
    #[cfg(target_os = "macos")]
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        for id in [
            "settings.context_menu.request",
            "settings.context_menu.accessibility",
            "settings.context_menu.automation",
        ] {
            assert!(win.try_find(id).is_none(), "{id}");
        }
    })
    .unwrap();
    actions(
        cx,
        &[
            "settings.sections.tabs",
            "settings.tabs.show",
            "settings.tabs.legacy",
            "settings.sections.transfer",
            "transfer.serial",
            "settings.sections.terminal",
            "design-profile-0",
            "terminal.design.bright_bold",
            "startup.view",
            "startup.open",
            "startup.here",
            "ok",
        ],
    );
    let saved = Settings::read();
    assert!(saved.options.parent_at_root && saved.options.always_root);
    assert!(saved.options.system_context_menu);
    assert!(saved.serial && saved.legacy_pane_keys && !saved.show_tabs && !saved.restore_layout);
    assert_eq!(saved.scheme, itinavis_terminal::Scheme::Light);
    assert!(saved.terminal_style.options.text.bright_bold);
    assert!(saved.pane_options(0).selection.cursor.mono && saved.pane_options(0).always_root);
    actions(cx, &["ctrl-,"]);
    cx.simulate_window_resize(window, size(px(760.), px(480.)));
    cx.run_until_parked();
    for (key, language) in crate::settings::LANGUAGES {
        actions(
            cx,
            &[
                "settings.general",
                "settings.language",
                key,
                "apply",
                "settings.selection",
            ],
        );
        assert_eq!(Settings::read().language, language);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let bounds = win.find("surface").bounds();
            assert!(bounds.right() <= win.viewport_size().width, "{bounds:?}");
            assert!(bounds.bottom() <= win.viewport_size().height, "{bounds:?}");
            for id in [
                "settings.current",
                "settings.style.both_row",
                "colors.subtle",
                "settings.style.active_sample",
                "settings.style.inactive_sample",
                "reset-section",
                "apply",
                "ok",
            ] {
                let control = win.find(id);
                assert!(control.visible(), "{id} {:?}", control.bounds());
                assert!(control.bounds().right() <= bounds.right(), "{id}");
            }
        })
        .unwrap();
    }
    let original = crate::settings::LANGUAGES
        .into_iter()
        .find(|(_, code)| *code == initial.language)
        .unwrap()
        .0;
    actions(
        cx,
        &[
            "settings.general",
            "settings.language",
            original,
            "apply",
            "toolbar.title",
            "toolbar.buttons",
        ],
    );
    std::fs::write(config_file("appearance").unwrap(), "{").unwrap();
    actions(cx, &["ok"]);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("settings-error").visible());
        assert!(workspace.read(cx).settings.buttons);
    })
    .unwrap();
    actions(cx, &["cancel"]);
}
