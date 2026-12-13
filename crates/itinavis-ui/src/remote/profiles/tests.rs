use super::{ConnectionForm, Profile, load, write_profile};
use crate::{Workspace, bind_keys};
use gpui_kit::{
    AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions, px, size, test::TestWindowExt,
};
use itinavis_files::{LocalFiles, Location};
use itinavis_terminal::Scheme;
use std::{fs, sync::Arc};

#[test]
fn malformed_profiles_are_not_treated_as_an_empty_list() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    assert!(load(&path).unwrap().is_empty());
    for data in [
        r#"{"p":{"host":"host","port":0,"user":"me","private_key":""}}"#,
        r#"{"p":{"host":"host","port":22,"user":"me","private_key":"","password":"bad"}}"#,
        r#"{"p":{"host":"host,*","port":22,"user":"me","private_key":""}}"#,
        "{",
    ] {
        fs::write(&path, data).unwrap();
        assert!(load(&path).is_err());
    }
}

#[test]
fn older_and_unknown_schemes_follow_the_new_session_setting() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    fs::write(&path, r#"{
        "old":{"host":"server","port":22,"user":"me","private_key":""},
        "future":{"host":"server","port":22,"user":"me","private_key":"","terminal_scheme":"future_scheme"}
    }"#).unwrap();
    let profiles = load(&path).unwrap();
    assert_eq!(profiles["old"].scheme(), None);
    assert_eq!(profiles["future"].scheme(), None);
    assert!(
        !serde_json::to_string(&profiles["old"])
            .unwrap()
            .contains("terminal_scheme")
    );
}

#[test]
fn edits_preserve_other_profiles_and_reject_stale_writes() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let mut profile = Profile {
        host: "server".into(),
        port: 2222,
        user: "me".into(),
        private_key: String::new(),
        terminal_scheme: None,
    };
    write_profile(&path, "first".into(), None, Some(profile.clone())).unwrap();
    write_profile(&path, "second".into(), None, Some(profile.clone())).unwrap();
    let previous = profile.clone();
    profile.port = 22;
    write_profile(&path, "first".into(), Some(&previous), Some(profile)).unwrap();
    assert!(matches!(
        write_profile(&path, "first".into(), Some(&previous), None),
        Err("ssh_conflict")
    ));
    let profiles = load(&path).unwrap();
    assert_eq!(profiles["second"].port, 2222);
    assert_eq!(profiles["first"].port, 22);
}

#[gpui_kit::test]
async fn save_update_select_and_remove_without_reusing_a_password(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            let folder = Location {
                source: Arc::new(LocalFiles),
                path: temp.path().into(),
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(760.), px(480.)),
                ))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let form = cx
        .update_window(window, |_, win, cx| {
            ConnectionForm::open(Ok(path.clone()), workspace.downgrade(), None, win, cx)
        })
        .unwrap();
    cx.run_until_parked();

    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("ssh-profiles").disabled(), Some(true));
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(form.read(cx).error, Some("ssh_invalid_host"));
        let host = win.find("host").bounds();
        for field in [
            "port",
            "user",
            "password",
            "keyfile",
            "ssh-scheme",
            "ssh_name",
        ] {
            assert_eq!(win.find(field).bounds().left(), host.left());
        }
        assert!(win.find("ssh-save").visible());
        assert!(win.find("ok").visible());
        assert!(win.find("ok").bounds().bottom() <= px(480.));
        for (field, value) in [
            ("host", "host.test"),
            ("user", "me"),
            ("keyfile", "my key"),
            ("password", "do-not-store"),
            ("ssh_name", "Работа"),
        ] {
            win.click(field, cx);
            win.input(value, cx);
        }
        win.click("ssh-scheme", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.press("down", cx);
        win.press("down", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(form.read(cx).selected_scheme(cx), Some(Scheme::Light));
        win.click("ssh-save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("do-not-store"));
    let profile = &load(&path).unwrap()["Работа"];
    assert_eq!(profile.port, 22);
    assert_eq!(profile.private_key, "my key");
    assert_eq!(profile.terminal_scheme.as_deref(), Some("terminal_light"));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("ssh-save").disabled(), Some(true));
        win.click("ssh-scheme", cx);
        win.press("down", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(load(&path).unwrap()["Работа"].scheme(), Some(Scheme::Light));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(form.read(cx).changed);
        assert_ne!(win.find("ssh-save").disabled(), Some(true));
        assert_eq!(form.read(cx).selected_scheme(cx), Some(Scheme::Dark));
        // A one-off color override must keep the profile's bookmarks.
        let (_, selected) = form.update(cx, |f, cx| f.connection(cx)).unwrap();
        assert_eq!(selected.as_deref(), Some("Работа"));
        win.click("user", cx);
        win.press("end", cx);
        win.input("2", cx);
        let (_, selected) = form.update(cx, |f, cx| f.connection(cx)).unwrap();
        assert!(selected.is_none());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(form.read(cx).changed);
        win.click("ssh-save", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let updated = load(&path).unwrap();
    assert_eq!(updated["Работа"].user, "me2");
    assert_eq!(updated["Работа"].scheme(), Some(Scheme::Dark));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("ssh-new", cx);
        assert_eq!(win.find("host").value(), Some(""));
        assert_eq!(form.read(cx).selected_scheme(cx), None);
        assert!(form.read(cx).password.read(cx).value().is_empty());
        win.click("password", cx);
        win.input("other-secret", cx);
        win.click("ssh-profiles", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.press("down", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("host").value(), Some("host.test"));
        assert_eq!(win.find("password").focused(), Some(true));
        assert_eq!(form.read(cx).selected_scheme(cx), Some(Scheme::Dark));
        let (options, selected) = form.update(cx, |f, cx| f.connection(cx)).unwrap();
        assert_eq!(selected.as_deref(), Some("Работа"));
        assert!(options.trusted_fingerprint.is_none());
        assert!(options.password.is_empty());
        win.input("another", cx);
        win.click("ssh-remove", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(load(&path).unwrap().is_empty());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("ssh_name").value(), Some("Работа"));
        assert!(form.read(cx).password.read(cx).value().is_empty());
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        assert!(workspace.read(cx).focus.is_focused(win));
    })
    .unwrap();
}
