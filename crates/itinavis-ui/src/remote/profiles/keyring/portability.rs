//! Transfer only the original, password-sealed identities. The authenticated name and
//! fingerprint must travel unchanged. No key file or password store is consulted.
use super::{EDIT, Entry, PathBuf, file, io, label, persist, read, validate, vault};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct KeyBackup(Vec<Entry>);

impl KeyBackup {
    pub(crate) fn available() -> bool {
        file()
            .and_then(std::fs::metadata)
            .is_ok_and(|m| m.len() > 2)
    }

    pub(crate) fn export() -> Result<Self, &'static str> {
        let entries = read(&file().map_err(|_| "vault.error")?)?;
        let backup = Self(entries);
        backup.check()?;
        Ok(backup)
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    fn check(&self) -> Result<(), &'static str> {
        validate(&self.0)?;
        if self.0.is_empty()
            || self.0.iter().any(|e| {
                e.name.trim().is_empty()
                    || !vault::is_sealed(&e.sealed)
                    || !e.fingerprint.strip_prefix("SHA256:").is_some_and(|s| {
                        s.len() == 43
                            && s.bytes()
                                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/'))
                    })
            })
        {
            return Err("vault.error");
        }
        Ok(())
    }

    pub(crate) fn prepare(self) -> Result<KeyImport, &'static str> {
        self.prepare_at(file().map_err(|_| "vault.error")?)
    }

    fn prepare_at(self, path: PathBuf) -> Result<KeyImport, &'static str> {
        self.check()?;
        let before = read(&path)?;
        let mut after = before.clone();
        let mut skipped = 0;
        for entry in self.0 {
            if after
                .iter()
                .any(|k| k.fingerprint == entry.fingerprint || k.name == entry.name)
            {
                skipped += 1;
                continue;
            }
            if after.len() >= 64 {
                return Err("keyring.duplicate");
            }
            after.push(entry);
        }
        Ok(KeyImport {
            path,
            before,
            after,
            skipped,
        })
    }
}

pub(crate) struct KeyImport {
    path: PathBuf,
    before: Vec<Entry>,
    after: Vec<Entry>,
    pub(crate) skipped: usize,
}

impl KeyImport {
    pub(crate) fn save_with(&self, save: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        if self.before.len() == self.after.len() {
            return save();
        }
        let error = |key| io::Error::other(label(key));
        let _guard = EDIT.lock().map_err(|_| error("vault.error"))?;
        if read(&self.path).map_err(error)? != self.before {
            return Err(error("settings.stale"));
        }
        let existed = self.path.try_exists()?;
        persist(&self.path, &self.after).map_err(error)?;
        if let Err(cause) = save() {
            if existed {
                persist(&self.path, &self.before).map_err(error)?;
            } else {
                std::fs::remove_file(&self.path)?;
            }
            return Err(cause);
        }
        Ok(())
    }
}

#[test]
fn encrypted_identity_moves_without_its_source_or_password_and_rolls_back() {
    use super::save;
    use ssh_key::{Algorithm, LineEnding, PrivateKey};
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("selected");
    let store = temp.path().join("keys.vault");
    let target = temp.path().join("other.vault");
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let encoded = key.to_openssh(LineEnding::LF).unwrap();
    std::fs::write(&source, encoded.as_bytes()).unwrap();
    let pass = "keyring-test-master";
    let entries = save(&store, &source, "Office".into(), pass).unwrap();
    let json = serde_json::to_string(&KeyBackup(entries)).unwrap();
    assert!(!json.contains("PRIVATE KEY") && !json.contains(pass));
    let decode = || serde_json::from_str::<KeyBackup>(&json).unwrap();
    let mut broken = decode();
    broken.0[0].sealed.clear();
    assert!(broken.prepare_at(target.clone()).is_err());
    let change = decode().prepare_at(target.clone()).unwrap();
    assert!(!target.exists());
    assert!(
        change
            .save_with(|| Err(io::Error::other("save failed")))
            .is_err()
    );
    assert!(!target.exists());
    change.save_with(|| Ok(())).unwrap();
    let moved = read(&target).unwrap();
    assert_eq!(moved[0].unlock(pass).unwrap().as_str(), encoded.as_str());
    assert!(moved[0].unlock("different").is_none());
    assert_eq!(decode().prepare_at(target.clone()).unwrap().skipped, 1);
    // Another editor has written the keyring since this draft was opened.
    assert!(change.save_with(|| Ok(())).is_err());
    assert!(read(&target).unwrap() == moved);
}

#[cfg(test)]
#[gpui_kit::test]
async fn choosing_keys_is_explicit_on_both_sides(cx: &mut gpui_kit::TestAppContext) {
    use crate::{Workspace, bind_keys};
    use gpui_kit::{AppContext, px, size, test::TestWindowExt};
    use itinavis_files::{LocalFiles, Location};
    use ssh_key::{Algorithm, LineEnding, PrivateKey};
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("test-key");
    let archive = temp.path().join("transfer.json");
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let text = key.to_openssh(LineEnding::LF).unwrap();
    std::fs::write(&source, text.as_bytes()).unwrap();
    let store = file().unwrap();
    super::save(&store, &source, "Office".into(), "test-master").unwrap();
    let folder = Location {
        source: std::sync::Arc::new(LocalFiles),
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
    cx.simulate_window_resize(window, size(px(920.), px(660.)));
    let click = |cx: &mut gpui_kit::TestAppContext, id: &'static str| {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match id {
                "ctrl-," => win.press(id, cx),
                "confirm-parts" => win.dispatch_action(
                    Box::new(gpui_kit::component::dialog::Confirm { secondary: false }),
                    cx,
                ),
                _ => win.click(id, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    click(cx, "ctrl-,");
    for include in [false, true] {
        click(cx, "settings-export");
        if include {
            click(cx, "settings.backup.sections.keys");
            click(cx, "settings.backup.sections.plugins");
        }
        click(cx, "confirm-parts");
        cx.simulate_new_path_selection(|_| Some(archive.clone()));
        cx.run_until_parked();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&archive).unwrap()).unwrap();
        assert_eq!(data.get("keys").is_some(), include);
        assert_eq!(data.get("plugins").is_some(), !include);
    }
    std::fs::remove_file(&store).unwrap();
    for (include, finish) in [(false, "apply"), (true, "cancel"), (true, "ok")] {
        click(cx, "settings-import");
        cx.simulate_path_prompt_response(|_| Some(vec![archive.clone()]));
        if include {
            click(cx, "settings.backup.sections.keys");
        }
        click(cx, "confirm-parts");
        assert!(!store.exists());
        click(cx, finish);
        if finish != "ok" {
            assert!(!store.exists());
        }
        if finish == "cancel" {
            click(cx, "ctrl-,");
        }
    }
    let entries = read(&store).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].unlock("test-master").unwrap().as_str(),
        text.as_str()
    );
}
