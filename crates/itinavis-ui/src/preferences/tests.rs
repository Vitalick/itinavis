use crate::{Settings, Workspace, bind_keys, settings::config_file};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis::label;
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

#[gpui_kit::test]
async fn settings_search_scope_apply_cancel_reset_and_failure(cx: &mut TestAppContext) {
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
            "terminal_amber",
            "startup_view",
            "pref_layout",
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
        actions(cx, &["general", key, "apply", "selection"]);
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
    actions(cx, &["general", original, "apply", "buttons"]);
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
