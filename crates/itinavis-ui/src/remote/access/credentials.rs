use super::*;
use profiles::vault::LoginKey;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

const ERROR: &str = "ssh.access.store_error";

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::remote) enum Method {
    #[default]
    Auto,
    Password,
    Key,
    Agent,
    Interactive,
    PublicKey,
    Prompts,
}

impl Method {
    pub(in crate::remote) const ALL: [Self; 7] = [
        Self::Auto,
        Self::Password,
        Self::Key,
        Self::Agent,
        Self::Interactive,
        Self::PublicKey,
        Self::Prompts,
    ];
    pub(in crate::remote) fn label(self) -> &'static str {
        match self {
            Self::Auto => "ssh.authentication.auto",
            Self::Password => "ssh.authentication.only_password",
            Self::Key => "ssh.keyfile",
            Self::Agent => "ssh.authentication.agent",
            Self::Interactive => "ssh.authentication.interactive",
            Self::PublicKey => "ssh.authentication.public_auto",
            Self::Prompts => "ssh.authentication.prompts_auto",
        }
    }
    pub(in crate::remote) fn source(self) -> Option<String> {
        Some(
            match self {
                Self::Auto => return None,
                Self::Password => "ssh_only_password",
                Self::Key => "ssh_only_key",
                Self::Agent => "ssh_agent",
                Self::Interactive => "ssh_interactive",
                Self::PublicKey => "ssh_public_auto",
                Self::Prompts => "ssh_prompts_auto",
            }
            .into(),
        )
    }
}

// Passwords never go into the JSON catalogue. The random reference is renewed
// for every password change so a failed catalogue write cannot change a login.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::remote) struct Account {
    pub title: String,
    pub user: String,
    pub method: Method,
    pub key: String,
    pub(super) reference: Option<[u8; 32]>,
}

impl Account {
    fn validate(&self) -> Result<(), &'static str> {
        if self.title.trim().is_empty()
            || self.title.len() > 128
            || self.title.contains(char::is_control)
            || self.title.contains("PRIVATE KEY-----")
            || !catalog::valid_name(&self.user)
            || self.user.trim().is_empty()
            || (self.method == Method::Key) == self.key.is_empty()
            || (self.method == Method::Password) != self.reference.is_some()
        {
            return Err("ssh.access.invalid");
        }
        validate_ssh_defaults(&self.user, &self.key)
    }

    pub(in crate::remote) fn password(&self) -> Result<Zeroizing<String>, &'static str> {
        match self.reference {
            Some(id) => LoginKey::account(id).load().ok_or(ERROR),
            None => Ok(Zeroizing::default()),
        }
    }
}

pub(in crate::remote) fn accounts() -> Result<Vec<Account>, &'static str> {
    let path = settings::config_file("login-accounts.json").map_err(|_| ERROR)?;
    read_accounts(&path)
}

fn read_accounts(path: &Path) -> Result<Vec<Account>, &'static str> {
    let entries: Vec<Account> = settings::read_json(path).map_err(|_| ERROR)?;
    let mut references = std::collections::BTreeSet::new();
    let mut titles = std::collections::BTreeSet::new();
    for a in &entries {
        a.validate()?;
        if !titles.insert(a.title.to_lowercase())
            || a.reference.is_some_and(|id| !references.insert(id))
        {
            return Err(ERROR);
        }
    }
    Ok(entries)
}

pub(super) fn save(
    previous: Option<&Account>,
    change: Option<(Account, Zeroizing<String>)>,
) -> Result<Vec<Account>, &'static str> {
    save_with(previous, change, |id| LoginKey::account(id).forget())
}

fn save_with(
    previous: Option<&Account>,
    change: Option<(Account, Zeroizing<String>)>,
    forget: impl Fn([u8; 32]) -> std::io::Result<()>,
) -> Result<Vec<Account>, &'static str> {
    let path = settings::config_file("login-accounts.json").map_err(|_| ERROR)?;
    fs::create_dir_all(path.parent().ok_or(ERROR)?).map_err(|_| ERROR)?;
    // The catalogue is replaced atomically. Hold a separate file lock until
    // the old secret has been retired, including across workspace processes.
    let guard = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path.with_extension("lock"))
        .map_err(|_| ERROR)?;
    guard.try_lock().map_err(|error| match error {
        fs::TryLockError::WouldBlock => "ssh.profile.conflict",
        fs::TryLockError::Error(_) => ERROR,
    })?;
    let original = read_accounts(&path)?;
    let mut list = original.clone();
    if let Some(old) = previous {
        let i = list
            .iter()
            .position(|a| a == old)
            .ok_or("ssh.profile.conflict")?;
        list.remove(i);
    }
    let old_id = previous.and_then(|a| a.reference);
    let mut new_id = None;
    if let Some((mut account, password)) = change {
        if list
            .iter()
            .any(|a| a.title.to_lowercase() == account.title.to_lowercase())
        {
            return Err("ssh.access.invalid");
        }
        if account.method == Method::Password {
            if password.is_empty() {
                account.reference = Some(
                    old_id
                        .filter(|_| previous.is_some_and(|p| p.user == account.user))
                        .ok_or("ssh.access.password_required")?,
                );
            } else {
                let mut id = [0; 32];
                SystemRandom::new().fill(&mut id).map_err(|_| ERROR)?;
                account.reference = Some(id);
            }
        } else {
            account.reference = None;
        }
        account.validate()?;
        new_id = account.reference;
        if let Some(id) = new_id.filter(|id| Some(*id) != old_id) {
            LoginKey::account(id)
                .store_protected(&password)
                .map_err(|_| ERROR)?;
        }
        list.push(account);
        list.sort_by_cached_key(|a| a.title.to_lowercase());
    }
    if settings::write_json(&path, &list).is_err() {
        if let Some(id) = new_id.filter(|id| Some(*id) != old_id) {
            let _ = forget(id);
        }
        return Err(ERROR);
    }
    if let Some(id) = old_id.filter(|id| Some(*id) != new_id)
        && forget(id).is_err()
    {
        // A locked service must not orphan the old credential. Retire a new
        // password only after the restored catalogue no longer refers to it.
        if settings::write_json(&path, &original).is_ok()
            && let Some(id) = new_id
        {
            let _ = forget(id);
        }
        return Err(ERROR);
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::{Account, Method, accounts, save};

    #[gpui_kit::test]
    async fn password_dialog_exposes_the_account_and_validation_error(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use super::super::PasswordEntry;
        use gpui_kit::{AppContext, Role, component::WindowExt, test::TestWindowExt};

        let entry = PasswordEntry(Account {
            title: "Test account".into(),
            user: "test".into(),
            method: Method::Password,
            key: String::new(),
            reference: Some([1; 32]),
        });
        let (window, _) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| gpui_kit::Empty))
            })
            .await
            .unwrap();
        cx.update_window(window, |_, win, cx| entry.edit(win, cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let name = win.find("account-name");
            assert_eq!(name.role(), Some(Role::Label));
            assert_eq!(name.label(), Some("Test account"));
            win.click("account-save", cx);
            win.render_frame(cx);
            let error = win.find("account-error");
            assert_eq!(error.role(), Some(Role::Alert));
            assert_eq!(
                error.label(),
                Some(itinavis::label("ssh.access.new_password_required").as_str())
            );
            assert_eq!(win.find("account-secret").focused(), Some(true));
            win.click("account-cancel", cx);
            assert!(!win.has_active_dialog(cx));
        })
        .unwrap();
        assert!(accounts().unwrap().is_empty());
    }

    #[test]
    #[ignore = "Uses a temporary random account in the system credential store"]
    fn rotate_saved_password_without_writing_secrets_to_the_catalogue() {
        if !super::profiles::vault::Lifetime::Protected.is_supported() {
            return;
        }
        let mut a = Account {
            title: "Test rotation".into(),
            user: "test".into(),
            method: Method::Password,
            key: String::new(),
            reference: None,
        };
        let put = |a: Account, p: &str| Some((a, super::Zeroizing::new(p.to_owned())));
        let one = save(None, put(a.clone(), "first test value"))
            .unwrap()
            .remove(0);
        let first = one.password();
        a.user = "updated".into();
        let reused = save(Some(&one), put(a.clone(), ""));
        let two = save(Some(&one), put(a, "second test value"))
            .unwrap()
            .remove(0);
        let second = two.password();
        let json =
            std::fs::read_to_string(super::settings::config_file("login-accounts.json").unwrap());
        save(Some(&two), None).unwrap();
        assert_eq!(&**first.unwrap(), "first test value");
        assert_eq!(&**second.unwrap(), "second test value");
        assert!(reused.is_err());
        assert!(!json.unwrap().contains("test value"));
        assert!(one.password().is_err() && two.password().is_err());
    }

    #[gpui_kit::test]
    #[ignore = "Uses a temporary random account in the system credential store"]
    async fn password_menu_refreshes_after_each_change(cx: &mut gpui_kit::TestAppContext) {
        use crate::remote::PasswordEntry;
        use gpui_kit::{AppContext, component::WindowExt, test::TestWindowExt};
        use itinavis_files::{LocalFiles, Location};
        use std::sync::Arc;
        if !super::profiles::vault::Lifetime::Protected.is_supported() {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        let (window, _workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                crate::bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| crate::Workspace::new(folder, win, cx))
                })
            })
            .await
            .unwrap();
        cx.run_until_parked();
        let a = Account {
            title: "Menu test".into(),
            user: "temporary".into(),
            method: Method::Password,
            key: String::new(),
            reference: None,
        };
        save(
            None,
            Some((a, super::Zeroizing::new("temporary value".to_owned()))),
        )
        .unwrap();
        let mut results = Vec::new();
        for value in ["first change", "second change"] {
            let previous = cx.update(|cx| PasswordEntry::revision(cx));
            let entry = PasswordEntry::list().remove(0);
            cx.update_window(window, |_, win, cx| entry.edit(win, cx))
                .unwrap();
            cx.run_until_parked();
            let changed = cx
                .update_window(window, |_, win, cx| {
                    win.render_frame(cx);
                    win.click("account-secret", cx);
                    win.input(value, cx);
                    win.click("account-save", cx);
                    !win.has_active_dialog(cx) && PasswordEntry::revision(cx) != previous
                })
                .unwrap();
            let account = accounts().unwrap().remove(0);
            results.push(changed && account.password().is_ok_and(|p| p.as_str() == value));
            cx.run_until_parked();
        }
        let account = accounts().unwrap().remove(0);
        save(Some(&account), None).unwrap();
        assert_eq!(results, [true, true]);
    }

    #[test]
    fn inaccessible_store_preserves_the_saved_account_for_retry() {
        let account = Account {
            title: "Test rollback".into(),
            user: "test".into(),
            method: Method::Password,
            key: String::new(),
            reference: Some([9; 32]),
        };
        let path = super::settings::config_file("login-accounts.json").unwrap();
        super::settings::write_json(&path, &[&account]).unwrap();
        let result = super::save_with(Some(&account), None, |_| {
            Err(std::io::ErrorKind::PermissionDenied.into())
        });
        assert_eq!(result.err(), Some(super::ERROR));
        assert!(accounts().unwrap() == [account]);
    }

    #[test]
    fn account_edits_respect_another_workspace_writers_lock() {
        let lock =
            std::fs::File::create(super::settings::config_file("login-accounts.lock").unwrap())
                .unwrap();
        lock.try_lock().unwrap();
        let a = Account {
            title: "Backup".into(),
            user: "ci".into(),
            method: Method::Agent,
            key: String::new(),
            reference: None,
        };
        assert_eq!(
            save(None, Some((a.clone(), Default::default()))).err(),
            Some("ssh.profile.conflict")
        );
        assert!(accounts().unwrap().is_empty());
        drop(lock);
        save(None, Some((a, Default::default()))).unwrap();
        assert_eq!(accounts().unwrap().len(), 1);
    }

    #[test]
    fn credentials_are_unique_and_reject_stale_edits() {
        let mut a = Account {
            title: "Build".into(),
            user: "ci".into(),
            method: Method::Agent,
            key: String::new(),
            reference: None,
        };
        let put = |a: Account| Some((a, Default::default()));
        let rows = save(None, put(a.clone())).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(save(None, put(a.clone())).is_err());
        a.title = "Deploy".into();
        save(rows.first(), put(a.clone())).unwrap();
        assert!(save(rows.first(), None).is_err());
        assert_eq!(accounts().unwrap()[0].title, "Deploy");
        save(Some(&a), None).unwrap();
        assert!(accounts().unwrap().is_empty());
        a.method = Method::Password;
        assert!(save(None, put(a)).is_err());
    }
}
