//! Workspace identities. The catalogue holds opaque ids only. Each key is
//! encrypted separately and unlocked only after the server key is trusted.
use super::*;
use itinavis_ssh::{MANAGED_PREFIX, ManagedKey, key_fingerprint};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read},
    path::Path,
    sync::Mutex,
};
use zeroize::Zeroizing;

mod portability;
pub(crate) use portability::{KeyBackup, KeyImport};

const LIMIT: usize = 64 * 1024;
static EDIT: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    fingerprint: String,
    sealed: Vec<u8>,
}

impl Entry {
    fn id(&self) -> String {
        format!("{MANAGED_PREFIX}{}", self.fingerprint)
    }
    fn binding(&self) -> String {
        format!("{}\n{}", self.id(), self.name)
    }

    fn unlock(&self, master: &str) -> Option<Zeroizing<String>> {
        let bytes =
            vault::decrypt(&self.binding(), master, Zeroizing::new(self.sealed.clone())).ok()?;
        let key = Zeroizing::new(std::str::from_utf8(&bytes).ok()?.to_string());
        (key_fingerprint(&key).as_ref() == Some(&self.fingerprint)).then_some(key)
    }
}

fn file() -> io::Result<PathBuf> {
    settings::config_file("ssh-identities.vault")
}

fn read(path: &Path) -> Result<Vec<Entry>, &'static str> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 20 * 1024 * 1024) {
        return Err("vault.error");
    }
    let list: Vec<Entry> = settings::read_json(path).map_err(|_| "vault.error")?;
    validate(&list)?;
    Ok(list)
}

fn validate(list: &[Entry]) -> Result<(), &'static str> {
    if list.len() > 64
        || list.iter().any(|e| {
            e.sealed.len() > LIMIT + 48
                || !e.fingerprint.starts_with("SHA256:")
                || e.fingerprint.len() > 80
                || e.name.len() > 128
                || e.name.contains(char::is_control)
        })
    {
        return Err("vault.error");
    }
    Ok(())
}

pub(in crate::remote) fn choices() -> Result<Vec<(PathBuf, String)>, &'static str> {
    let path = file().map_err(|_| "vault.error")?;
    Ok(read(&path)?
        .into_iter()
        .map(|entry| (entry.id().into(), entry.name))
        .collect())
}

pub(in crate::remote) fn identities() -> Vec<ManagedKey> {
    file()
        .ok()
        .and_then(|path| read(&path).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|entry| ManagedKey {
            id: entry.id().into(),
            name: entry.name.clone(),
            fingerprint: Some(entry.fingerprint.clone()),
            unlock: Box::new(move |master| entry.unlock(master)),
        })
        .collect()
}

fn persist(path: &Path, list: &[Entry]) -> Result<(), &'static str> {
    // Compact JSON stays below the reader limit even for 64 maximum-size keys.
    let bytes = serde_json::to_vec(list).map_err(|_| "vault.error")?;
    itinavis_config::write_config(path, &bytes).map_err(|_| "vault.error")
}

fn save(
    path: &Path,
    source: &Path,
    name: String,
    master: &str,
) -> Result<Vec<Entry>, &'static str> {
    if name.trim().is_empty()
        || name.len() > 128
        || name.contains(char::is_control)
        || master.chars().count() < 8
    {
        return Err("keyring.require");
    }
    let input = std::fs::File::open(source).map_err(|_| "ssh.error.key")?;
    if !input
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= LIMIT as u64)
    {
        return Err("ssh.error.key");
    }
    let mut key = Zeroizing::new(String::new());
    input
        .take((LIMIT + 1) as u64)
        .read_to_string(&mut key)
        .map_err(|_| "ssh.error.key")?;
    if key.len() > LIMIT {
        return Err("ssh.error.key");
    }
    let fingerprint = key_fingerprint(&key).ok_or("ssh.error.key")?;
    let mut item = Entry {
        name,
        fingerprint,
        sealed: vec![],
    };
    item.sealed = vault::encrypt(
        &item.binding(),
        master,
        Zeroizing::new(std::mem::take(&mut *key).into_bytes()),
    )
    .map_err(|_| "vault.error")?;
    let _guard = EDIT.lock().map_err(|_| "vault.error")?;
    let mut list = read(path)?;
    if list.len() >= 64
        || list
            .iter()
            .any(|e| e.fingerprint == item.fingerprint || e.name == item.name)
    {
        return Err("keyring.duplicate");
    }
    list.push(item);
    persist(path, &list)?;
    Ok(list)
}

fn remove(path: &Path, id: &str) -> Result<Vec<Entry>, &'static str> {
    let _guard = EDIT.lock().map_err(|_| "vault.error")?;
    let mut list = read(path)?;
    list.retain(|e| e.id() != id);
    persist(path, &list)?;
    Ok(list)
}

#[cfg(test)]
mod tests;

struct KeyringView {
    owner: WeakEntity<Manager>,
    assign: bool,
    entries: Vec<Entry>,
    busy: bool,
    error: Option<&'static str>,
}

impl Manager {
    pub(super) fn resolve_key_name(&mut self, cx: &mut Context<Self>) {
        self.managed_key_name = None;
        let id = text(&self.key, cx);
        if !id.starts_with(MANAGED_PREFIX) {
            return;
        }
        let job = cx.background_spawn(async move {
            let entries = read(&file().ok()?).ok()?;
            let entry = entries.into_iter().find(|entry| entry.id() == id)?;
            Some((id, entry.name))
        });
        cx.spawn(async move |owner, cx| {
            if let Some((id, name)) = job.await {
                let _ = owner.update(cx, |m, cx| {
                    if text(&m.key, cx) == id {
                        m.managed_key_name = Some((id, name));
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn keyring(&self, assign: bool, win: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let ring = cx.new(|cx| {
            let path = file();
            let work = cx.background_spawn(async move { read(&path.map_err(|_| "vault.error")?) });
            cx.spawn(async move |entity: WeakEntity<KeyringView>, cx| {
                let result = work.await;
                let _ = entity.update(cx, |v, cx| v.finish(result, cx));
            })
            .detach();
            KeyringView {
                owner,
                assign,
                entries: vec![],
                busy: true,
                error: None,
            }
        });
        win.open_dialog(cx, move |d, _, _| {
            d.title(label("keyring.title"))
                .width(px(640.))
                .child(ring.clone())
        });
    }
}

impl KeyringView {
    fn finish(&mut self, result: Result<Vec<Entry>, &'static str>, cx: &mut Context<Self>) {
        self.busy = false;
        self.error = result.as_ref().err().copied();
        if let Ok(entries) = result {
            self.entries = entries;
        }
        cx.notify();
    }

    fn import(&self, win: &mut Window, cx: &mut Context<Self>) {
        key_picker::pick(win, cx, |ring, source, win, cx| {
            let source = match source {
                Ok(source) => source,
                Err(error) => {
                    ring.error = Some(error);
                    cx.notify();
                    return;
                }
            };
            ring.error = None;
            cx.notify();
            let owner = cx.weak_entity();
            let name = cx.new(|cx| {
                InputState::new(win, cx).default_value(
                    source
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string(),
                )
            });
            let master = cx.new(|cx| InputState::new(win, cx).masked(true));
            let repeat = cx.new(|cx| InputState::new(win, cx).masked(true));
            win.open_alert_dialog(cx, move |d, _, _| {
                let (owner, source, name, master, repeat) = (
                    owner.clone(),
                    source.clone(),
                    name.clone(),
                    master.clone(),
                    repeat.clone(),
                );
                d.confirm()
                    .title(label("keyring.add"))
                    .footer(buttons("vault.store"))
                    .child(label("keyring.require"))
                    .child(label("keyring.name"))
                    .child(Input::new(&name).aria_label(label("keyring.name")))
                    .child(label("vault.master"))
                    .child(Input::new(&master).aria_label(label("vault.master")))
                    .child(label("vault.repeat"))
                    .child(Input::new(&repeat).aria_label(label("vault.repeat")))
                    .on_ok(move |_, _, cx| {
                        let pass = Zeroizing::new(master.read(cx).value().to_string());
                        let same = pass.as_str() == repeat.read(cx).value().as_ref();
                        let name = name.read(cx).value().trim().to_owned();
                        let source = source.clone();
                        let _ = owner.update(cx, |ring, cx| {
                            if !same {
                                ring.error = Some("keyring.mismatch");
                                cx.notify();
                                return;
                            }
                            ring.run(move |path| save(path, &source, name, &pass), cx);
                        });
                        true
                    })
            });
        });
    }

    fn run(
        &mut self,
        operation: impl FnOnce(&Path) -> Result<Vec<Entry>, &'static str> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let path = file();
        let job = cx.background_spawn(async move { operation(&path.map_err(|_| "vault.error")?) });
        cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |v, cx| v.finish(result, cx));
        })
        .detach();
    }
}

impl Render for KeyringView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(label("keyring.help"))
            .child(
                div()
                    .id("identity-list")
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .children(self.entries.iter().enumerate().map(|(i, entry)| {
                        let id = entry.id();
                        let remove_id = id.clone();
                        let name = entry.name.clone();
                        let used = self.owner.upgrade().is_none_or(|m| {
                            m.read(cx)
                                .store
                                .read(cx)
                                .data
                                .profiles
                                .iter()
                                .any(|p| p.private_key == id)
                        });
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .py_1()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .child(div().truncate().child(name.clone()))
                                    .child(div().text_xs().child(entry.fingerprint.clone())),
                            )
                            .when(self.assign, |d| {
                                let name = name.clone();
                                d.child(
                                    Button::new(("key-use", i))
                                        .small()
                                        .label(label("keyring.use"))
                                        .disabled(self.busy)
                                        .on_click(cx.listener(move |v, _, win, cx| {
                                            let _ = v.owner.update(cx, |m, cx| {
                                                m.use_key(id.clone(), win, cx);
                                                m.managed_key_name =
                                                    Some((id.clone(), name.clone()));
                                            });
                                            win.close_dialog(cx);
                                        })),
                                )
                            })
                            .child(
                                Button::new(("key-remove", i))
                                    .small()
                                    .ghost()
                                    .label(label(if used {
                                        "keyring.used"
                                    } else {
                                        "vault.remove"
                                    }))
                                    .disabled(self.busy || used)
                                    .on_click(cx.listener(move |_, _, win, cx| {
                                        let owner = cx.weak_entity();
                                        let name = name.clone();
                                        let id = remove_id.clone();
                                        win.open_alert_dialog(cx, move |d, _, _| {
                                            let owner = owner.clone();
                                            let id = id.clone();
                                            d.confirm()
                                                .title(label("vault.remove"))
                                                .child(name.clone())
                                                .child(label("keyring.delete"))
                                                .footer(buttons("vault.remove"))
                                                .on_ok(move |_, _, cx| {
                                                    let id = id.clone();
                                                    let _ = owner.update(cx, |r, cx| {
                                                        r.run(move |path| remove(path, &id), cx)
                                                    });
                                                    true
                                                })
                                        });
                                    })),
                            )
                    })),
            )
            .when_some(self.error, |d, e| {
                d.child(div().text_color(cx.theme().danger).child(label(e)))
            })
            .child(
                Button::new("key-import")
                    .small()
                    .primary()
                    .disabled(self.busy)
                    .label(label("keyring.add"))
                    .on_click(cx.listener(|v, _, win, cx| v.import(win, cx))),
            )
    }
}
