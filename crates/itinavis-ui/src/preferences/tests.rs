use crate::{Settings, Workspace, bind_keys, settings::config_file};
use gpui_kit::component::ActiveTheme;
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis::label;
use itinavis_files::{LocalFiles, Location};
use itinavis_files_ui::{FileDesign, FileLayout};
use std::sync::Arc;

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
            if matches!(id, "ctrl-," | "enter") {
                win.press(id, cx);
            } else {
                assert!(win.find(id).visible(), "{id}");
                win.click(id, cx);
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
    action(cx, "enter");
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
    action(cx, "portable-all");
    action(cx, "pref_port_servers");
    action(cx, "enter");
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
        action(cx, "enter");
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
        let entry = entries
            .iter()
            .find(|e| {
                win.try_find(SharedString::from(format!("plugin-configure-{}", e.id)))
                    .is_some_and(|el| el.visible())
            })
            .unwrap();
        win.click(
            SharedString::from(format!("plugin-configure-{}", entry.id)),
            cx,
        );
        win.render_frame(cx);
        assert!(win.find("plugin-chooser").visible());
        for other in entries {
            let row = SharedString::from(format!("plugin-row-{}", other.id));
            assert_eq!(win.try_find(row).is_some(), entry.id == other.id);
        }
        win.click("plugins-back", cx);
        win.render_frame(cx);
        assert!(win.find("plugins-page").visible());
    })
    .unwrap();
    for action in ["custom_bars", "pref_command", "pref_rail", "ok"] {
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
        win.click("file_list", cx);
        win.render_frame(cx);
        for id in ["compact", "exact", "brackets", "pref_current", "pref_all"] {
            assert!(win.find(id).visible(), "{id}");
        }
        let mut controls: Vec<ElementId> = [
            "compact",
            "exact",
            "brackets",
            "suffix_dir",
            "viewer-size-units",
            "startup_listing",
            "file_design",
            "show_hidden",
            "dim_hidden",
        ]
        .into_iter()
        .map(ElementId::from)
        .collect();
        if cfg!(windows) {
            controls.extend(["show_system", "dot_files"].map(ElementId::from));
        }
        check_page(win, cx, controls);
        win.click("pref_icons", cx);
        win.render_frame(cx);
        check_page(
            win,
            cx,
            [
                "icons_mode",
                "icons_local",
                "icons_network",
                "icons_removable",
                "icons_list",
                "icons_tiles",
                "icons_shortcuts",
                "hidden_badge",
                "icons_system_badge",
                "icons_bind",
                "icons_folder",
            ]
            .map(ElementId::from)
            .to_vec(),
        );
        assert!(win.find("settings-search").visible());
        win.click("startup_view", cx);
        win.render_frame(cx);
        win.click("startup_open", cx);
        win.render_frame(cx);
        win.click("startup_pair", cx);
        win.render_frame(cx);
        let mut controls: Vec<ElementId> =
            ["startup_open", "navigation_question", "pref_reset_layout"]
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
                        let query = if label("show_hidden").contains("скрытые") {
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
        ("pref_russian", "ru")
    } else {
        ("pref_english", "en")
    };
    actions(
        cx,
        &["ctrl-,", "pref_language", other, "pref_theme", "dark"],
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
        assert!(win.find("show_hidden").visible());
        assert!(win.try_find("compact").is_none());
        assert!(win.try_find("selection").is_none());
        win.within("settings-search").click("clean", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("settings-search").value(), Some(""));
        assert!(win.find("selection").visible());
    })
    .unwrap();
    actions(cx, &["settings-search", "find-hidden"]);
    actions(cx, &["pref_current", "show_hidden", "apply"]);
    let saved = Settings::read();
    assert!(saved.options.show_hidden && saved.pane_options(1).show_hidden);
    assert!(!saved.pane_options(0).show_hidden);
    actions(cx, &["show_hidden", "cancel"]);
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert!(!w.settings.pane_options(0).show_hidden);
        assert!(w.settings.pane_options(1).show_hidden);
    });
    actions(
        cx,
        &["ctrl-,", "selection", "pref_current", "mono_font", "cancel"],
    );
    assert!(!Settings::read().pane_options(0).selection.cursor.mono);
    actions(
        cx,
        &[
            "ctrl-,",
            "file_list",
            "file_design",
            "design_finder",
            "startup_listing",
            "view_gallery",
            "apply",
            "pref_current",
            "file_design",
            "design_explorer",
            "startup_listing",
            "view_large_icons",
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
            "selection",
            "pref_current",
            "mono_font",
            "apply",
            "file_list",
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
    actions(
        cx,
        &[
            "ctrl-,",
            "pref_navigation",
            "parent_at_root",
            "pref_drives",
            "pref_always_root",
            "pref_tabs",
            "pref_show_tabs",
            "pref_legacy",
            "pref_transfer",
            "serial",
            "pref_terminal",
            "terminal_colors",
            "terminal_amber",
            "startup_view",
            "startup_open",
            "startup_here",
            "ok",
        ],
    );
    let saved = Settings::read();
    assert!(saved.options.parent_at_root && saved.options.always_root);
    assert!(saved.serial && saved.legacy_pane_keys && !saved.show_tabs && !saved.restore_layout);
    assert_eq!(saved.scheme, itinavis_terminal::Scheme::Amber);
    assert!(saved.pane_options(0).selection.cursor.mono && saved.pane_options(0).always_root);
    actions(cx, &["ctrl-,"]);
    cx.simulate_window_resize(window, size(px(760.), px(480.)));
    cx.run_until_parked();
    for (language, key) in [("en", "pref_english"), ("ru", "pref_russian")] {
        actions(cx, &["general", "pref_language", key, "apply", "selection"]);
        assert_eq!(Settings::read().language, language);
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let bounds = win.find("surface").bounds();
            assert!(bounds.right() <= win.viewport_size().width, "{bounds:?}");
            assert!(bounds.bottom() <= win.viewport_size().height, "{bounds:?}");
            for id in [
                "pref_current",
                "both_row",
                "subtle",
                "active_sample",
                "inactive_sample",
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
    let original = if initial.language == "en" {
        "pref_english"
    } else {
        "pref_russian"
    };
    actions(
        cx,
        &[
            "general",
            "pref_language",
            original,
            "apply",
            "custom_bars",
            "buttons",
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
