use super::super::{Manager, Page, Store, editor};
use super::{read, remove, save};
use crate::{Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use itinavis_ssh::AuthMethod;
use std::sync::Arc;

#[gpui_kit::test]
async fn file_picker_replaces_the_login_only_after_a_private_key_is_chosen(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("Мой ключ");
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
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
    cx.simulate_window_resize(window, size(px(1050.), px(760.)));
    let form = cx
        .update_window(window, |_, win, cx| {
            let store = Store::open(Ok(temp.path().join("profiles.json")), cx);
            workspace.update(cx, |w, cx| {
                Manager::dialog(store, w.active, Page::Account, None, win, cx)
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        form.update(cx, |m, cx| {
            m.authentication.update(cx, |f, cx| {
                f.set_selected_value(&"ssh_only_password", win, cx)
            });
            m.password
                .update(cx, |f, cx| f.set_value("previous", win, cx));
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    let choose = |cx: &mut TestAppContext, button: &'static str, path| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(button, cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files && !options.directories && !options.multiple);
            path
        });
        cx.run_until_parked();
    };
    choose(cx, "pick-key-file", None);
    form.update(cx, |m, cx| {
        assert_eq!(m.error, None);
        assert_eq!(m.password.read(cx).value().as_str(), "previous");
        assert_eq!(m.profile(cx).method(true), AuthMethod::Password);
    });
    choose(cx, "pick-key-file", Some(vec![file.with_extension("pub")]));
    form.update(cx, |m, cx| {
        assert_eq!(m.error, Some("ssh_public_key_file"));
        assert_eq!(m.password.read(cx).value().as_str(), "previous");
    });
    choose(cx, "pick-key-file", Some(vec![file.clone()]));
    form.update(cx, |m, cx| {
        assert_eq!(m.error, None);
        assert!(m.password.read(cx).value().is_empty());
        let patch = m.profile(cx);
        assert_eq!(patch.agent.as_deref(), Some("ssh_only_key"));
        assert_eq!(patch.method(false), AuthMethod::Key(file.clone()));

        // A batch assignment must also replace an explicit agent preference.
        let mut server = patch.clone();
        server.agent = Some("ssh_agent".to_owned());
        server.private_key.clear();
        server.prefs.last_identity = Some("old".to_owned());
        let changes = editor::apply_changes(&mut server, &patch, &["keyfile"].into());
        assert_eq!(changes.len(), 2);
        assert_eq!(server, patch);
    });
    cx.update_window(window, |_, win, cx| {
        form.update(cx, |m, cx| {
            let id = format!("{}SHA256:fixture", itinavis_ssh::MANAGED_PREFIX);
            m.use_key(id.clone(), win, cx);
            m.managed_key_name = Some((id, "My key".into()));
        });
        win.render_frame(cx);
        assert!(win.find("ssh-assigned-key").visible());
        assert!(win.try_find("keyfile").is_none());
        win.click("ssh-unassign-key", cx);
        win.render_frame(cx);
        assert!(win.find("keyfile").visible());
        assert_eq!(form.read(cx).profile(cx).method(false), AuthMethod::Auto);
        form.update(cx, |m, cx| m.close_form(win, cx));
        workspace.update(cx, |w, cx| {
            // Hold the queue to inspect the request without opening a socket.
            w.connecting = true;
            w.quick_connect(win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    choose(cx, "pick-quick-key", Some(vec![file.clone()]));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("host", cx);
        win.input("host.test", cx);
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    workspace.update(cx, |w, _| {
        let request = w.server_queue.pop_front().unwrap();
        assert_eq!(request.method, AuthMethod::Key(file));
        assert_eq!(request.profile, None);
    });
}

#[test]
fn encrypted_identity_copy_survives_removal_of_the_source_and_rejects_tampering() {
    use ssh_key::{Algorithm, LineEnding, PrivateKey};
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("selected");
    let store = temp.path().join("keys.vault");
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let encoded = key.to_openssh(LineEnding::LF).unwrap();
    std::fs::write(&source, encoded.as_bytes()).unwrap();
    let pass = "test-master";
    save(&store, &source, "test".into(), pass).unwrap();
    assert!(matches!(
        save(&store, &source, "duplicate".into(), pass),
        Err("keyring_duplicate")
    ));
    let sealed = std::fs::read_to_string(&store).unwrap();
    assert!(!sealed.contains("PRIVATE KEY") && !sealed.contains(pass));
    std::fs::remove_file(&source).unwrap();
    let mut entry = read(&store).unwrap().pop().unwrap();
    assert!(
        entry
            .unlock(pass)
            .is_some_and(|s| s.as_str() == encoded.as_str())
    );
    assert!(entry.unlock("wrong").is_none());
    entry.name = "tampered".into();
    assert!(entry.unlock(pass).is_none());
    assert!(remove(&store, &entry.id()).unwrap().is_empty());
    assert!(read(&store).unwrap().is_empty());
}
