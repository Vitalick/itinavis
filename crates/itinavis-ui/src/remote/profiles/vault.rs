//! Passwords are endpoint-specific. Passphrases belong to encrypted identities. Neither the master
//! password nor plaintext values are persisted in the profile catalogue.
use super::{Field, Manager, Profile, Storage, buttons, settings};
use crate::{
    App, AppContext, Button, ButtonVariants, Context, Disableable, Div, Input, InputState,
    ParentElement, Sizable, Styled, Window, WindowExt, div, label,
};
use ring::{
    aead, digest, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use std::{io, num::NonZeroU32, path::Path};
use zeroize::Zeroizing;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::SecretService as System;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Keychain as System;
#[cfg(any(test, not(any(windows, target_os = "linux", target_os = "macos"))))]
mod unsupported;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
use unsupported::Unsupported as System;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::CredentialManager as System;

trait SystemVault {
    const LABEL: Option<&'static str>;

    fn access(action: Action, tag: &str, payload: Secret) -> io::Result<Option<Secret>>;

    fn run(action: Action, path: &Path, payload: Secret) -> io::Result<Option<Secret>> {
        if payload.len() > MAX {
            return Err(denied());
        }
        let value = Self::access(action, &system_tag(path), payload)?;
        if value.as_ref().is_some_and(|v| v.len() > MAX) {
            return Err(denied());
        }
        Ok(value)
    }

    /// Forgetting an already absent verified login succeeds. Manual deletion
    /// still reports the error through the regular vault action.
    fn forget_login(path: &Path) -> io::Result<()> {
        match Self::run(Action::Remove, path, Secret::default()) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result.map(|_| ()),
        }
    }
}

pub(in crate::remote) fn system_label() -> Option<&'static str> {
    System::LABEL
}

// Keep the original Windows identifier. No workspace paths, usernames or
// endpoint details need to be visible in the system store's metadata.
fn system_tag(path: &Path) -> String {
    let id = digest::digest(&digest::SHA256, path.as_os_str().as_encoded_bytes());
    id.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn unavailable_system_vault_declines_every_action() {
    use unsupported::Unsupported;
    let path = Path::new("unused");
    assert!(Unsupported::LABEL.is_none());
    for action in [Action::Load, Action::Store, Action::Change, Action::Remove] {
        assert_eq!(
            Unsupported::run(action, path, Secret::default())
                .unwrap_err()
                .kind(),
            io::ErrorKind::Unsupported
        );
    }
    assert_eq!(
        Unsupported::forget_login(path).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
}

const MAGIC: &[u8; 4] = b"ITV1";
const MAX: usize = 64 * 1024;
#[test]
fn process_secret_is_bound_to_login_and_key() {
    let options = itinavis_ssh::Options {
        host: "example.invalid".into(),
        port: 22,
        user: "test".into(),
        password: String::new(),
        private_key: None,
        agent: None,
        challenges: None,
        trusted_fingerprint: None,
    };
    let key = LoginKey::new(1, &options, None, None);
    let mut other = options.clone();
    other.user = "another".into();
    assert_ne!(key, LoginKey::new(1, &other, None, None));
    assert_ne!(key, LoginKey::new(2, &options, None, None));
    assert_ne!(
        key,
        LoginKey::new(1, &options, Some(Path::new("id")), Some("fp"))
    );
    key.clone()
        .store(Lifetime::Process, Zeroizing::new("demo".into()))
        .unwrap();
    assert_eq!(&**key.load().unwrap(), "demo");
    PROCESS.lock().unwrap().remove(&key);
}
#[test]
#[ignore = "Uses a temporary random identity in the system credential store"]
fn system_identity_roundtrip() {
    if !Lifetime::Protected.is_supported() {
        return;
    }
    let mut id = [0; 32];
    SystemRandom::new().fill(&mut id).unwrap();
    let key = LoginKey::identity(id);
    key.clone()
        .store(
            Lifetime::Protected,
            Zeroizing::new("temporary test value".into()),
        )
        .unwrap();
    key.forget_process().unwrap();
    let read = key.load_scoped();
    key.forget().unwrap();
    assert!(matches!(read,Some((Lifetime::Protected, value)) if *value=="temporary test value"));
    assert!(key.load().is_none());
    key.forget().unwrap();
}

#[test]
#[ignore = "Uses a temporary profile in the system credential store"]
fn system_profile_roundtrip() {
    if !Lifetime::Protected.is_supported() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join("one.vault");
    let other = dir.path().join("two.vault");
    let run = |action, bytes: &[u8]| System::run(action, &profile, Secret::new(bytes.to_vec()));
    run(Action::Store, b"temporary").unwrap();
    let replacement = "[\"тест\",\"a b\",\"\"]".as_bytes();
    run(Action::Store, replacement).unwrap();
    let loaded = run(Action::Load, &[]);
    let unrelated = System::run(Action::Load, &other, Secret::default());
    run(Action::Remove, &[]).unwrap();
    assert_eq!(loaded.unwrap().unwrap().as_slice(), replacement);
    assert_eq!(unrelated.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(
        run(Action::Remove, &[]).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert!(!profile.exists());
}

type Secret = Zeroizing<Vec<u8>>;

/// Store only verified SSH credentials. This namespace is disjoint from the
/// manual vault and never used for keyboard-interactive or second factors.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::remote) struct LoginKey(String);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::remote) enum Lifetime {
    #[default]
    Once,
    Process,
    Protected,
}

impl Lifetime {
    pub(in crate::remote) fn is_supported(self) -> bool {
        self != Self::Protected || system_label().is_some()
    }
}

use std::{collections::BTreeMap, sync::Mutex};
static PROCESS: Mutex<BTreeMap<LoginKey, Zeroizing<String>>> = Mutex::new(BTreeMap::new());

impl LoginKey {
    pub(in crate::remote) fn identity(id: [u8; 32]) -> Self {
        let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
        Self(format!("key-{hex}"))
    }

    pub(in crate::remote) fn account(id: [u8; 32]) -> Self {
        let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
        Self(format!("account-{hex}"))
    }

    fn is_identity(&self) -> bool {
        self.0.starts_with("key-")
    }
    pub(in crate::remote) fn new(
        profile: u64,
        options: &itinavis_ssh::Options,
        key: Option<&Path>,
        fingerprint: Option<&str>,
    ) -> Self {
        let binding = serde_json::to_vec(&(
            profile,
            options.host.to_ascii_lowercase(),
            options.port,
            &options.user,
            key.map(|p| p.as_os_str().as_encoded_bytes()),
            fingerprint,
        ))
        .expect("serializable login binding");
        let hash = digest::digest(&digest::SHA256, &binding);
        Self(hash.as_ref().iter().map(|b| format!("{b:02x}")).collect())
    }

    fn path(&self) -> io::Result<std::path::PathBuf> {
        settings::config_file(&format!("verified-ssh-{}.vault", self.0))
    }

    pub(in crate::remote) fn load(&self) -> Option<Zeroizing<String>> {
        self.load_scoped().map(|(_, value)| value)
    }

    pub(in crate::remote) fn load_scoped(&self) -> Option<(Lifetime, Zeroizing<String>)> {
        if let Some(value) = PROCESS.lock().ok()?.get(self) {
            return Some((Lifetime::Process, value.clone()));
        }
        if !Lifetime::Protected.is_supported() {
            return None;
        }
        let bytes = System::run(Action::Load, &self.path().ok()?, Secret::default()).ok()??;
        Some((
            Lifetime::Protected,
            Zeroizing::new(std::str::from_utf8(&bytes).ok()?.to_owned()),
        ))
    }

    pub(in crate::remote) fn store(
        self,
        scope: Lifetime,
        secret: Zeroizing<String>,
    ) -> io::Result<()> {
        match scope {
            Lifetime::Once => return Ok(()),
            Lifetime::Process => {}
            Lifetime::Protected => self.store_protected(&secret)?,
        }
        PROCESS.lock().map_err(|_| denied())?.insert(self, secret);
        Ok(())
    }

    // Named accounts read the current value from the system store and never
    // put an extra copy in the verified SSH login cache.
    pub(in crate::remote) fn store_protected(&self, secret: &str) -> io::Result<()> {
        System::run(
            Action::Store,
            &self.path()?,
            Secret::new(secret.as_bytes().to_vec()),
        )?;
        Ok(())
    }

    pub(in crate::remote) fn forget_process(&self) -> io::Result<()> {
        PROCESS.lock().map_err(|_| denied())?.remove(self);
        Ok(())
    }

    pub(in crate::remote) fn forget(&self) -> io::Result<()> {
        self.forget_process()?;
        if Lifetime::Protected.is_supported() {
            System::forget_login(&self.path()?)?;
        }
        Ok(())
    }
}

#[test]
fn vault_binds_the_endpoint_and_checks_integrity_before_rekey_or_delete() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("vault");
    let payload = b"not a real credential";
    let pass = "test-master";
    vault(
        Action::Store,
        &file,
        "one",
        pass,
        pass,
        Secret::new(payload.to_vec()),
    )
    .unwrap();
    let mut saved = std::fs::read(&file).unwrap();
    assert!(!saved.windows(payload.len()).any(|w| w == payload));
    assert!(decrypt("other", pass, Secret::new(saved.clone())).is_err());
    saved[42] ^= 1;
    assert!(decrypt("one", pass, Secret::new(saved)).is_err());
    vault(
        Action::Change,
        &file,
        "one",
        pass,
        "new-password",
        Secret::default(),
    )
    .unwrap();
    assert!(vault(Action::Remove, &file, "one", pass, "", Secret::default()).is_err());
    assert_eq!(
        vault(
            Action::Load,
            &file,
            "one",
            "new-password",
            "",
            Secret::default()
        )
        .unwrap()
        .unwrap()
        .as_slice(),
        payload
    );
    vault(
        Action::Remove,
        &file,
        "one",
        "new-password",
        "",
        Secret::default(),
    )
    .unwrap();
    assert!(!file.exists());
}

fn binding(p: &Profile) -> String {
    let bytes = serde_json::to_vec(&(
        p.id,
        &p.host,
        p.port,
        p.effective_user(),
        &p.private_key,
        &p.storage,
        &p.agent,
    ))
    .expect("profile");
    digest::digest(&digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn key(master: &str, salt: &[u8]) -> io::Result<aead::LessSafeKey> {
    if master.is_empty() {
        return Err(denied());
    }
    let mut buffer = Zeroizing::new([0; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600_000).unwrap(),
        salt,
        master.as_bytes(),
        &mut *buffer,
    );
    aead::UnboundKey::new(&aead::AES_256_GCM, &*buffer)
        .map(aead::LessSafeKey::new)
        .map_err(|_| denied())
}

// A settings export can contain many separately protected keys. Use the same
// vault envelope but bind it to a distinct purpose and keep per-key limits.
pub(crate) struct SettingsFileProtection;

impl SettingsFileProtection {
    pub(crate) const FORMAT: &'static str = "itinavis-protected-settings-v1";
    pub(crate) const MAX_SIZE: usize = 28 * 1024 * 1024;

    pub(crate) fn encrypt(password: &str, data: Secret) -> io::Result<Vec<u8>> {
        if password.chars().count() < 8 {
            return Err(denied());
        }
        seal(Self::FORMAT, password, data, Self::MAX_SIZE)
    }

    pub(crate) fn decrypt(password: &str, data: Secret) -> io::Result<Secret> {
        unseal(Self::FORMAT, password, data, Self::MAX_SIZE)
    }
}

pub(super) fn encrypt(id: &str, master: &str, bytes: Secret) -> io::Result<Vec<u8>> {
    seal(id, master, bytes, MAX)
}

fn seal(id: &str, master: &str, mut bytes: Secret, limit: usize) -> io::Result<Vec<u8>> {
    if bytes.len() > limit {
        return Err(denied());
    }
    let random = SystemRandom::new();
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    random.fill(&mut salt).map_err(|_| denied())?;
    random.fill(&mut nonce).map_err(|_| denied())?;
    key(master, &salt)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(id.as_bytes()),
            &mut *bytes,
        )
        .map_err(|_| denied())?;
    Ok([MAGIC.as_slice(), &salt, &nonce, &bytes].concat())
}

pub(super) fn is_sealed(data: &[u8]) -> bool {
    valid_envelope(data, MAX)
}

fn valid_envelope(data: &[u8], limit: usize) -> bool {
    data.starts_with(MAGIC) && (48..=limit + 48).contains(&data.len())
}

pub(super) fn decrypt(id: &str, master: &str, data: Secret) -> io::Result<Secret> {
    unseal(id, master, data, MAX)
}

fn unseal(id: &str, master: &str, mut data: Secret, limit: usize) -> io::Result<Secret> {
    if !valid_envelope(&data, limit) {
        return Err(denied());
    }
    let key = key(master, &data[4..20])?;
    let nonce = aead::Nonce::try_assume_unique_for_key(&data[20..32]).map_err(|_| denied())?;
    let plain = key
        .open_in_place(nonce, aead::Aad::from(id.as_bytes()), &mut data[32..])
        .map_err(|_| denied())?;
    Ok(Zeroizing::new(plain.to_vec()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Load,
    Store,
    Remove,
    Change,
}
impl Action {
    fn title(self) -> &'static str {
        match self {
            Self::Load => "vault.load",
            Self::Store => "vault.store",
            Self::Remove => "vault.remove",
            Self::Change => "vault.change",
        }
    }
}

fn vault(
    action: Action,
    file: &Path,
    id: &str,
    password: &str,
    next: &str,
    secret: Secret,
) -> io::Result<Option<Secret>> {
    use std::io::Read;
    if action == Action::Store {
        if password.chars().count() < 8 || password != next {
            return Err(denied());
        }
        let data = encrypt(id, password, secret)?;
        return itinavis_config::write_config(file, &data).map(|_| None);
    }
    let mut encrypted = Secret::default();
    std::fs::File::open(file)?
        .take((MAX + 49) as u64)
        .read_to_end(&mut encrypted)?;
    let plain = decrypt(id, password, encrypted)?;
    match action {
        Action::Load => return Ok(Some(plain)),
        Action::Change => {
            if next.chars().count() < 8 {
                return Err(denied());
            }
            let new = encrypt(id, next, plain)?;
            itinavis_config::write_config(file, &new)?;
        }
        Action::Remove => std::fs::remove_file(file)?,
        Action::Store => unreachable!(),
    }
    Ok(None)
}

impl Manager {
    pub(super) fn forget_login(&self, key: LoginKey, win: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let key = key.clone();
            dialog
                .confirm()
                .title(label(if key.is_identity() {
                    "ssh.credentials.forget_key"
                } else {
                    "ssh.credentials.forget"
                }))
                .footer(buttons("vault.remove"))
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |_, cx| {
                        let key = key.clone();
                        let job = cx.background_spawn(async move { key.forget() });
                        cx.spawn(async move |owner, cx| {
                            let result = job.await;
                            let _ = owner.update(cx, |m, cx| {
                                m.error = result.err().map(|_| "vault.error");
                                cx.notify();
                            });
                        })
                        .detach();
                    });
                    true
                })
        });
    }

    pub(super) fn access_fields(&self, cx: &App) -> Option<Vec<Field>> {
        let form = &self.storage;
        match form.settings(cx) {
            Some(Storage::S3 { ask: true, .. }) => Some(vec![
                form.access.clone(),
                form.secret.clone(),
                form.token.clone(),
            ]),
            Some(Storage::Web { .. } | Storage::Ftp { .. }) => {
                Some(vec![form.web_password.clone()])
            }
            None if matches!(
                super::value(&self.authentication, cx),
                "ssh_password_key" | "ssh_only_key" | "ssh_only_password"
            ) =>
            {
                Some(vec![self.password.clone()])
            }
            _ => None,
        }
    }

    pub(super) fn valid_access(&self, cx: &App) -> bool {
        self.unlocked
            .as_ref()
            .is_none_or(|key| *key == binding(&self.profile(cx)))
    }

    pub(super) fn lock_fields(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        for field in [
            &self.password,
            &self.storage.web_password,
            &self.storage.access,
            &self.storage.secret,
            &self.storage.token,
        ] {
            field.update(cx, |v, cx| v.set_value("", win, cx));
        }
        self.unlocked = None;
        self.error = None;
        cx.notify();
    }

    pub(super) fn vault_bar(&self, busy: bool, cx: &Context<Self>) -> Div {
        let mut bar = div().flex().flex_col().gap_1();
        for (use_system_vault, caption) in [(false, Some("vault.master")), (true, system_label())] {
            let Some(caption) = caption else { continue };
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .child(label(caption));
            for action in [Action::Load, Action::Store, Action::Change, Action::Remove] {
                if use_system_vault && action == Action::Change {
                    continue;
                }
                row = row.child(
                    Button::new((action.title(), use_system_vault as usize))
                        .xsmall()
                        .ghost()
                        .label(label(action.title()))
                        .disabled(busy)
                        .on_click(cx.listener(move |m, _, win, cx| {
                            m.vault_prompt(action, use_system_vault, win, cx)
                        })),
                );
            }
            bar = bar.child(row);
        }
        bar.child(
            Button::new("vault-clear")
                .xsmall()
                .ghost()
                .label(label("vault.clear"))
                .on_click(cx.listener(|m, _, win, cx| m.lock_fields(win, cx))),
        )
    }

    fn vault_prompt(
        &mut self,
        action: Action,
        use_system_vault: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let profile = self.profile(cx);
        if self.store.read(cx).data.profile(profile.id) != Some(&profile) || !self.valid_access(cx)
        {
            self.error = Some("vault.changed");
            cx.notify();
            return;
        }
        let id = binding(&profile);
        let master = cx.new(|cx| InputState::new(win, cx).masked(true));
        let next = cx.new(|cx| InputState::new(win, cx).masked(true));
        let weak = cx.weak_entity();
        win.open_alert_dialog(cx, move |d, _, _| {
            let mut d = d
                .confirm()
                .title(label(action.title()))
                .footer(buttons(action.title()))
                .child(profile.caption());
            if action == Action::Store {
                d = d.child(label("vault.overwrite"))
            }
            if !use_system_vault {
                d = d
                    .child(label("vault.master"))
                    .child(Input::new(&master).aria_label(label("vault.master")));
                if matches!(action, Action::Store | Action::Change) {
                    let caption = label(if action == Action::Store {
                        "vault.repeat"
                    } else {
                        "vault.new"
                    });
                    d = d
                        .child(caption.clone())
                        .child(Input::new(&next).aria_label(caption));
                }
            }
            let (weak, id, master, next) = (weak.clone(), id.clone(), master.clone(), next.clone());
            d.on_ok(move |_, win, cx| {
                let password = Zeroizing::new(master.read(cx).value().to_string());
                let new = Zeroizing::new(next.read(cx).value().to_string());
                let _ = weak.update(cx, |m, cx| {
                    let Some(fields) = m.access_fields(cx) else {
                        return;
                    };
                    if binding(&m.profile(cx)) != id {
                        m.error = Some("vault.changed");
                        cx.notify();
                        return;
                    }
                    let mut data = Secret::default();
                    if action == Action::Store {
                        let values = Zeroizing::new(
                            fields
                                .iter()
                                .map(|f| f.read(cx).value().to_string())
                                .collect::<Vec<_>>(),
                        );
                        if values[0].is_empty() || values.get(1).is_some_and(String::is_empty) {
                            m.error = Some("vault.error");
                            cx.notify();
                            return;
                        }
                        *data = serde_json::to_vec(&*values).expect("strings");
                    }
                    let identity = id.clone();
                    let job = cx.background_spawn(async move {
                        let path = settings::config_file(&format!("{identity}.vault"))?;
                        if use_system_vault {
                            return System::run(action, &path, data);
                        }
                        vault(action, &path, &identity, &password, &new, data)
                    });
                    let key = id.clone();
                    cx.spawn_in(win, async move |owner, cx| {
                        let result = job.await;
                        let _ = owner.update_in(cx, |m, win, cx| {
                            if binding(&m.profile(cx)) != key {
                                return;
                            }
                            match result {
                                Ok(Some(bytes)) => {
                                    let Ok(values) = serde_json::from_slice::<Vec<String>>(&bytes)
                                    else {
                                        m.error = Some("vault.error");
                                        cx.notify();
                                        return;
                                    };
                                    let values = Zeroizing::new(values);
                                    if values.len() != fields.len() {
                                        m.error = Some("vault.error");
                                        cx.notify();
                                        return;
                                    }
                                    for (field, v) in fields.iter().zip(values.iter()) {
                                        field.update(cx, |f, cx| f.set_value(v.clone(), win, cx));
                                    }
                                    m.unlocked = Some(key);
                                    m.error = None;
                                }
                                Ok(None) => m.lock_fields(win, cx),
                                Err(_) => m.error = Some("vault.error"),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                });
                true
            })
        });
    }
}
