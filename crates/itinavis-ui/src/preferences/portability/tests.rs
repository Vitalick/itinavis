use super::SettingsFile;
use crate::{Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::sync::Arc;

#[gpui_kit::test]
async fn tools_export_protected_settings_import_and_remove_password(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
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
    cx.simulate_window_resize(window, size(px(1050.), px(1000.)));
    let step = |cx: &mut TestAppContext, id: &'static str| {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match id {
                "export" => workspace.update(cx, |w, cx| w.export_settings(win, cx)),
                "change" => workspace.update(cx, |w, cx| w.configuration_passphrase(win, cx)),
                "master" => workspace.update(cx, |w, cx| {
                    w.perform(crate::menus::Item::MasterPassword, win, cx)
                }),
                "settings" => workspace.update(cx, |w, cx| w.preferences(win, cx)),
                "escape" => win.press(id, cx),
                "confirm" => win.dispatch_action(
                    Box::new(gpui_kit::component::dialog::Confirm { secondary: false }),
                    cx,
                ),
                _ => {
                    assert!(win.find(id).visible(), "{id}");
                    win.click(id, cx);
                    if id.starts_with("settings.backup.password.") {
                        win.input("example password", cx);
                    }
                }
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    step(cx, "export");
    step(cx, "protect-settings");
    step(cx, "settings.backup.password.new");
    step(cx, "confirm");
    assert!(!cx.did_prompt_for_new_path());
    step(cx, "settings.backup.password.repeat");
    step(cx, "confirm");
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| Some(path.clone()));
    cx.run_until_parked();
    assert!(SettingsFile::read(&path).unwrap().protected);
    step(cx, "settings");
    step(cx, "settings-import");
    cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
    step(cx, "settings.backup.password.current");
    step(cx, "confirm");
    step(cx, "portable-all");
    step(cx, "escape");
    step(cx, "escape");
    step(cx, "change");
    cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
    step(cx, "settings.backup.password.current");
    step(cx, "remove-settings-password");
    step(cx, "confirm");
    let file = SettingsFile::read(&path).unwrap();
    assert!(!file.protected);
    assert!(file.open("").unwrap().plugins.is_some());

    let appearance = crate::settings::config_file("appearance").unwrap();
    let profile = itinavis_config::Protection::for_settings(&appearance).unwrap();
    assert!(!profile.required().unwrap());
    step(cx, "master");
    step(cx, "settings.backup.password.new");
    step(cx, "settings.backup.password.repeat");
    step(cx, "confirm");
    assert!(profile.required().unwrap());
    assert!(!SettingsFile::read(&path).unwrap().protected);
    step(cx, "master");
    step(cx, "settings.backup.password.current");
    step(cx, "remove-settings-password");
    step(cx, "confirm");
    assert!(!profile.required().unwrap());
}
