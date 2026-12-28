use super::{Arc, Item, LocalFiles, Location, Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use ssh_key::{Algorithm, HashAlg, LineEnding, PrivateKey};
use std::{io::Write, time::Duration};
use zeroize::Zeroizing;

// This agent may already contain keys. A failed assertion must never leave
// the temporary identity loaded or remove any other identity.
struct TemporaryIdentity(String);

impl Drop for TemporaryIdentity {
    fn drop(&mut self) {
        if let Ok(rows) = itinavis_ssh::agent_keys()
            && rows.iter().any(|key| key.fingerprint == self.0)
        {
            let _ = itinavis_ssh::unload_identity(self.0.clone());
        }
    }
}

#[gpui_kit::test]
#[ignore = "Run alone with a live OpenSSH agent and ITINAVIS_TEST_AGENT=temporary-key"]
async fn live_agent_key_from_tools(cx: &mut TestAppContext) {
    assert_eq!(
        std::env::var("ITINAVIS_TEST_AGENT").as_deref(),
        Ok("temporary-key")
    );
    let temp = crate::tests::unlinked_tempdir();
    itinavis_config::set_workspace(temp.path().join("workspace")).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    crate::tests::use_window_menu(cx);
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
    cx.simulate_window_resize(window, size(px(1160.), px(780.)));
    cx.run_until_parked();
    let before = itinavis_ssh::agent_keys().expect("OpenSSH agent unavailable");
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let fingerprint = key.public_key().fingerprint(HashAlg::Sha256).to_string();
    assert!(before.iter().all(|k| k.fingerprint != fingerprint));
    let mut file = tempfile::NamedTempFile::new_in(temp.path()).unwrap();
    let original = key.to_openssh(LineEnding::LF).unwrap();
    file.write_all(original.as_bytes()).unwrap();
    let path = file.into_temp_path();

    let settle = |cx: &mut TestAppContext| {
        cx.background_executor
            .advance_clock(Duration::from_millis(330));
        cx.run_until_parked();
    };
    let click = |cx: &mut TestAppContext, button: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(button, cx);
        })
        .unwrap();
        settle(cx);
    };
    click(cx, "tools-menu");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let item = menu.find_by_label(&itinavis::label(Item::AgentKeys.label()));
        menu.click(item.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    settle(cx);
    click(cx, "access-add");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| Some(vec![path.to_path_buf()]));
    settle(cx);
    let _cleanup = TemporaryIdentity(fingerprint.clone());
    click(cx, "ok");
    let keys = itinavis_ssh::agent_keys().unwrap();
    assert_eq!(keys.len(), before.len() + 1);
    assert!(
        keys.iter()
            .any(|k| k.fingerprint == fingerprint && k.algorithm == "ssh-ed25519")
    );
    click(cx, "access-refresh");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        // Only select the test fingerprint actually displayed by the manager.
        let row = (0..keys.len())
            .find(|i| {
                win.find(("access-row", *i))
                    .label()
                    .is_some_and(|s| s.ends_with(&fingerprint))
            })
            .expect("temporary identity not visible in the manager");
        win.click(("access-row", row), cx);
    })
    .unwrap();
    settle(cx);
    click(cx, "access-remove");
    click(cx, "ok");
    let remaining = itinavis_ssh::agent_keys().unwrap();
    assert!(remaining.len() == before.len() && before.iter().all(|k| remaining.contains(k)));
    let retained = Zeroizing::new(std::fs::read(&path).unwrap());
    assert!(retained.as_slice() == original.as_bytes());
    click(cx, "access-close");
}
