use super::super::{Manager, Page, Store, editor};
use super::{read, remove, save};
use crate::{Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use itinavis_ssh::AuthMethod;
use std::sync::Arc;

#[gpui_kit::test]
async fn batch_preview_names_both_keys_and_saves_only_the_reference(cx: &mut TestAppContext) {
    use super::super::catalog::{self, Catalog, Profile};
    use super::Entry;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profiles.json");
    let entries = ["Old", "New"].map(|name| Entry {
        name: name.into(),
        fingerprint: format!("SHA256:{name}"),
        sealed: vec![],
    });
    super::persist(&super::file().unwrap(), &entries).unwrap();
    let mut before = Catalog::default();
    for id in 1..=3 {
        before
            .save_profile(Profile {
                id,
                host: format!("server-{id}.test"),
                name: format!("Server {id}"),
                group: String::new(),
                user: "test".into(),
                port: 22,
                private_key: entries[0].id(),
                agent: None,
                storage: None,
                favorite: false,
                prefs: Default::default(),
            })
            .unwrap();
    }
    catalog::save(&path, &Catalog::default(), before).unwrap();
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
    cx.simulate_window_resize(window, size(px(1260.), px(900.)));
    let store = cx.update(|cx| Store::open(Ok(path.clone()), cx));
    cx.run_until_parked();
    store.update(cx, |s, _| s.checked = [1, 3].into());
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            Manager::dialog(store, w.active, Page::Batch, None, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    for id in ["pick-managed-key", "key-use", "ssh-save", "ok"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match id {
                "key-use" => win.click(("key-use", 1usize), cx),
                "ok" => {
                    for server in [1usize, 3] {
                        let row = win.find(("batch-change", server));
                        let line = row.label().unwrap();
                        assert!(
                            line.contains("Old (SHA256:Old)") && line.contains("New (SHA256:New)"),
                            "{line}"
                        );
                        assert!(!line.contains(itinavis_ssh::MANAGED_PREFIX));
                    }
                    assert!(win.try_find(("batch-change", 2usize)).is_none());
                    win.click(id, cx);
                }
                _ => win.click(id, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    let after = catalog::load(&path).unwrap();
    for id in 1..=3 {
        assert_eq!(
            after.profile(id).unwrap().private_key,
            entries[usize::from(id != 2)].id()
        );
    }
}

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
        assert_eq!(m.error, Some("ssh.credentials.public_key_file"));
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
        let changes = editor::apply_changes(&mut server, &patch, &["ssh.keyfile"].into());
        assert_eq!(changes.len(), 2);
        assert_eq!(server, patch);
        let mut next = patch.clone();
        server.private_key = format!("{}SHA256:old", itinavis_ssh::MANAGED_PREFIX);
        next.private_key = format!("{}SHA256:new", itinavis_ssh::MANAGED_PREFIX);
        let changes =
            editor::apply_named_changes(&mut server, &next, &["ssh.keyfile"].into(), |id| {
                (id == next.private_key).then(|| "Work key".to_owned())
            })
            .join("\n");
        assert!(changes.contains("Work key (SHA256:new)") && changes.contains("SHA256:old"));
        assert!(!changes.contains(itinavis_ssh::MANAGED_PREFIX));
        assert_eq!(server.private_key, next.private_key);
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
            w.open_connection_form(win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    choose(cx, "pick-quick-key", Some(vec![file.clone()]));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("ssh.host", cx);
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
        Err("keyring.duplicate")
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
