use super::*;
use gpui_kit::{px, size, test::TestWindowExt};
use itinavis_plugins::{Plugin, enabled};
use std::env;

const BUTTON: &str = "plugin-button-import:sources";
const PANEL: &str = "plugin-panel-import:sources";
const SETTINGS: &str = "plugin-row-settings-import:sources";

// The native registry lives for the process lifetime, as do the installed DLLs.
// Exercise startup three times in a single temporary profile.
#[gpui_kit::test]
async fn plugin_sidebar_restart(cx: &mut TestAppContext) {
    let Some(phase) = env::var_os("ITINAVIS_TEST_SIDEBAR_PHASE") else {
        if !enabled(Plugin::Import) {
            return;
        }
        let profile = tempfile::tempdir().unwrap();
        for phase in ["pin", "disabled", "enabled"] {
            let status = std::process::Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tabs::persistence::tests::plugin_sidebar::plugin_sidebar_restart",
                    "--nocapture",
                ])
                .env("ITINAVIS_TEST_SIDEBAR_PHASE", phase)
                .env("ITINAVIS_TEST_SIDEBAR_ROOT", profile.path())
                .status()
                .unwrap();
            assert!(status.success(), "{phase}");
        }
        assert!(profile.path().join("complete").is_file());
        return;
    };
    let root = std::path::PathBuf::from(env::var_os("ITINAVIS_TEST_SIDEBAR_ROOT").unwrap());
    itinavis_config::set_workspace(root.clone()).unwrap();
    let file = root.join("workspace.json");
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: root.clone(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            crate::bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1240.), px(900.)));
    cx.run_until_parked();
    let act = |cx: &mut TestAppContext,
               action: &dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let click = |cx: &mut TestAppContext, id: &'static str| act(cx, &|win, cx| win.click(id, cx));
    if phase == "pin" {
        click(cx, "server-button");
        click(cx, "pin-servers");
        click(cx, BUTTON);
        click(cx, "plugin-pin-import:sources");
        click(cx, "plugin-hide-import:sources");
        act(cx, &|win, cx| {
            assert!(win.try_find(PANEL).is_none());
            assert!(!workspace.read(cx).pinned_plugin_sections()["import:sources"]);
        });
        click(cx, BUTTON);
        act(cx, &|win, cx| {
            assert!(win.find(PANEL).visible());
            assert!(workspace.read(cx).pinned_plugin_sections()["import:sources"]);
            assert!(
                win.find("commands-library").bounds().bottom() <= win.find(BUTTON).bounds().top()
            );
            workspace.update(cx, |w, cx| {
                w.settings.bars.rail = false;
                cx.notify();
            });
        });
        act(cx, &|win, cx| {
            assert!(win.try_find(BUTTON).is_none() && win.try_find(PANEL).is_none());
            workspace.update(cx, |w, cx| {
                w.settings.bars.rail = true;
                cx.notify();
            });
        });
        itinavis_plugins::save_disabled(&["import".into()].into()).unwrap();
    } else {
        let saved: SavedLayout = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            saved.pinned_plugin_sections.contains_key("import:sources"),
            phase == "disabled"
        );
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| w.restore_desktop(saved, false, win, cx));
        })
        .unwrap();
        cx.run_until_parked();
        if phase == "disabled" {
            act(cx, &|win, _| {
                assert!(!enabled(Plugin::Import));
                assert!(win.try_find(BUTTON).is_none() && win.try_find(PANEL).is_none());
            });
            itinavis_plugins::save_disabled(&Default::default()).unwrap();
        } else {
            assert_eq!(
                itinavis_plugins::registry()
                    .sidebar_sections()
                    .filter(|(p, _)| *p == Plugin::Import)
                    .count(),
                1
            );
            click(cx, BUTTON);
            act(cx, &|win, cx| win.press("left", cx));
            act(cx, &|win, cx| {
                assert!(win.try_find(SETTINGS).is_none());
                win.press("right", cx);
            });
            act(cx, &|win, cx| {
                assert!(win.find(SETTINGS).visible());
                win.press("down", cx);
                win.press("enter", cx);
            });
            act(cx, &|win, _| assert!(win.find("import-ini").visible()));
            std::fs::write(root.join("complete"), []).unwrap();
        }
    }
    act(cx, &|win, cx| {
        assert!(win.find("server-list").visible());
        let w = workspace.read(cx);
        assert!(w.server_view.pinned);
        settings::write_json(&file, &w.snapshot(cx)).unwrap();
    });
}
