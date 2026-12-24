//! Merge saved connections without importing machine-specific paths, history or login ids.
use super::*;
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ServerBackup {
    groups: Vec<String>,
    profiles: Vec<Profile>,
}

fn portable_profile(p: &mut Profile) {
    // Managed identities are linked by fingerprint, even when keys travel separately.
    // Never let an imported profile select a private key file on the destination.
    if !p.private_key.starts_with(itinavis_ssh::MANAGED_PREFIX) {
        p.private_key.clear();
        if p.agent.as_deref() == Some("ssh_only_key") {
            p.agent = None;
        }
    }
    p.prefs.last_identity = None;
    if p.prefs
        .local_dir
        .as_ref()
        .is_some_and(|path| settings::saved_local_path(path.as_ref()).is_none())
    {
        p.prefs.local_dir = None;
    }
}

impl ServerBackup {
    pub(crate) fn export() -> Result<Self, &'static str> {
        let path =
            settings::config_file("ssh-profiles.json").map_err(|_| "ssh.profile.read_error")?;
        let data = catalog::load(&path).map_err(|_| "ssh.profile.read_error")?;
        Ok(Self::from_catalog(data))
    }

    pub(super) fn selected(data: &Catalog, ids: &BTreeSet<u64>) -> Self {
        let mut selected = data.clone();
        selected
            .profiles
            .retain(|p| ids.contains(&p.id) && !matches!(p.storage, Some(Storage::Unavailable(_))));
        selected.groups.retain(|g| {
            selected
                .profiles
                .iter()
                .any(|p| tree::group_contains(g, &p.group))
        });
        Self::from_catalog(selected)
    }

    fn from_catalog(mut data: Catalog) -> Self {
        // Unknown storage plugins may have embedded secrets in their opaque payload.
        data.profiles
            .retain(|p| !matches!(p.storage, Some(Storage::Unavailable(_))));
        for p in &mut data.profiles {
            p.prefs = p.prefs.resolved(&data.defaults);
            portable_profile(p);
        }
        Self {
            groups: data.groups,
            profiles: data.profiles,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.profiles.len()
    }

    pub(crate) fn prepare(self) -> Result<ServerImport, &'static str> {
        let path =
            settings::config_file("ssh-profiles.json").map_err(|_| "ssh.profile.read_error")?;
        let before = catalog::load(&path).map_err(|_| "ssh.profile.read_error")?;
        let mut after = before.clone();
        let mut names: BTreeSet<_> = after
            .profiles
            .iter()
            .map(|p| (p.group.clone(), p.name.to_lowercase()))
            .collect();
        let mut skipped = 0;
        for group in self.groups {
            after.ensure_group(&group)?;
        }
        for mut p in self.profiles {
            if matches!(p.storage, Some(Storage::Unavailable(_)))
                || !names.insert((p.group.clone(), p.name.to_lowercase()))
            {
                skipped += 1;
                continue;
            }
            portable_profile(&mut p);
            for forward in &mut p.prefs.forwards {
                forward.enabled = false;
            }
            if p.prefs.logging.is_some() {
                p.prefs.logging = Some(crate::terminal::Logging::Off);
            }
            // Credentials and saved sessions on this computer are bound to local ids.
            p.id = after.new_id();
            after.ensure_group(&p.group)?;
            after.profiles.push(p);
        }
        after.validate()?;
        Ok(ServerImport {
            path,
            before,
            after,
            skipped,
        })
    }
}

pub(crate) struct ServerImport {
    path: PathBuf,
    before: Catalog,
    after: Catalog,
    pub(crate) skipped: usize,
}

impl ServerImport {
    pub(super) fn save_profiles_with(
        path: PathBuf,
        before: Catalog,
        after: Catalog,
        save: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<Catalog> {
        let mut import = Self {
            path,
            before,
            after,
            skipped: 0,
        };
        import.save_with(save)?;
        Ok(import.after)
    }

    pub(crate) fn save_with(&mut self, save: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        if self.before == self.after {
            // Duplicate-only imports must not publish a stale catalog over a later edit.
            self.after = catalog::load(&self.path)?;
            return save();
        }
        let error = |key| io::Error::other(label(key));
        self.after = catalog::save_change(&self.path, &self.before, self.after.clone(), true)
            .map_err(error)?;
        if let Err(cause) = save() {
            catalog::save(&self.path, &self.after, self.before.clone()).map_err(error)?;
            return Err(cause);
        }
        Ok(())
    }

    pub(crate) fn publish(self, owner: &Entity<Workspace>, cx: &mut App) -> BTreeMap<u64, String> {
        let mut windows = Workspace::workspaces(cx).collect::<Vec<_>>();
        if !windows.contains(owner) {
            windows.push(owner.clone());
        }
        let can_undo = catalog::before_import(&self.path, &self.after).is_ok();
        for window in windows {
            let w = window.read(cx);
            let store = w
                .servers
                .as_ref()
                .map(|manager| manager.read(cx).store.clone())
                .or_else(|| w.server_store.0.get().cloned());
            if let Some(store) = store {
                store.update(cx, |s, cx| {
                    if !s.busy && s.path.as_ref() == Some(&self.path) {
                        s.replace_data(self.after.clone(), cx);
                        s.can_undo_import = can_undo;
                        s.error = None;
                        cx.notify();
                    }
                });
            }
        }
        self.after
            .profiles
            .into_iter()
            .map(|p| (p.id, p.name))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Catalog, Profile, ServerBackup, catalog, io, settings};

    fn profile(name: &str, id: u64) -> Profile {
        Profile {
            storage: None,
            id,
            name: name.into(),
            group: "Office/Linux".into(),
            favorite: true,
            host: "db.example.test".into(),
            port: 2222,
            user: "test".into(),
            private_key: "/local/id_ed25519".into(),
            agent: Some("ssh_only_key".into()),
            prefs: catalog::Preferences {
                last_identity: Some("private-path".into()),
                forwards: vec![itinavis_ssh::PortForward {
                    enabled: true,
                    remote: false,
                    dynamic: false,
                    listen_port: 9090,
                    host: "localhost".into(),
                    port: 8080,
                }],
                ..Default::default()
            },
        }
    }

    #[test]
    fn merge_preserves_existing_profiles_and_links_only_managed_keys() {
        let path = settings::config_file("ssh-profiles.json").unwrap();
        let mut original = Catalog::default();
        original.ensure_group("Empty").unwrap();
        original.ensure_group("Office/Linux").unwrap();
        original.defaults.keepalive_secs = Some(30);
        let mut managed = profile("App", 20);
        managed.private_key = format!("{}SHA256:{}", itinavis_ssh::MANAGED_PREFIX, "A".repeat(43));
        original.profiles = vec![profile("DB", 10), managed.clone(), profile("API", 30)];
        original.recent = vec![20];
        catalog::save(&path, &Catalog::default(), original).unwrap();
        let backup = ServerBackup::export().unwrap();
        let wire = serde_json::to_string(&backup).unwrap();
        assert!(
            !wire.contains("/local/") && !wire.contains("private-path") && !wire.contains("recent")
        );
        let mut local = Catalog::default();
        local.ensure_group("Office/Linux").unwrap();
        let mut existing = profile("db", 20);
        existing.host = "local.example.test".into();
        local.profiles.push(existing.clone());
        local.recent.push(20);
        settings::write_json(&path, &local).unwrap();
        let mut plan = backup.prepare().unwrap();
        assert_eq!(plan.skipped, 1);
        assert_eq!(catalog::load(&path).unwrap(), local);
        assert!(
            plan.save_with(|| Err(io::Error::other("settings failed")))
                .is_err()
        );
        assert_eq!(catalog::load(&path).unwrap(), local);
        plan.save_with(|| Ok(())).unwrap();
        let result = catalog::load(&path).unwrap();
        assert_eq!(result.recent, [20]);
        assert_eq!(result.profile(20), Some(&existing));
        assert!(result.groups.contains(&"Empty".to_string()));
        assert_eq!(result.profiles.len(), 3);
        let added = &result.profiles[1];
        assert_eq!(added.private_key, managed.private_key);
        assert_eq!(added.prefs.keepalive_secs, Some(30));
        assert!(added.favorite && !added.prefs.forwards[0].enabled);
        assert!(result.profiles[2].private_key.is_empty());
        assert_eq!(result.profiles[2].agent, None);
        assert_eq!(catalog::before_import(&path, &result).unwrap(), local);
    }

    #[test]
    fn selected_backup_includes_only_ancestors_and_portable_fields() {
        let mut data = Catalog::default();
        data.ensure_group("Other").unwrap();
        data.save_profile(profile("First", 1)).unwrap();
        data.save_profile(profile("Second", 2)).unwrap();
        let selection = ServerBackup::selected(&data, &[2].into());
        assert_eq!(selection.groups, ["Office", "Office/Linux"]);
        assert_eq!(selection.len(), 1);
        assert_eq!(selection.profiles[0].name, "Second");
        assert!(selection.profiles[0].private_key.is_empty());
        assert!(selection.profiles[0].prefs.last_identity.is_none());
        let path = settings::config_file("selection.json").unwrap();
        crate::preferences::write_server_backup(selection, &path).unwrap();
        let document: serde_json::Value = settings::read_json(&path).unwrap();
        assert_eq!(document["format"], "itinavis-preferences-v2");
        assert!(document.get("keys").is_none());
        let profiles: ServerBackup = serde_json::from_value(document["servers"].clone()).unwrap();
        assert_eq!(profiles.prepare().unwrap().after.profiles.len(), 1);
    }

    #[test]
    fn edits_after_preview_are_not_overwritten() {
        let path = settings::config_file("ssh-profiles.json").unwrap();
        let mut plan = ServerBackup {
            groups: vec![],
            profiles: vec![profile("One", 1)],
        }
        .prepare()
        .unwrap();
        let mut changed = Catalog::default();
        changed.ensure_group("Other").unwrap();
        catalog::save(&path, &Catalog::default(), changed.clone()).unwrap();
        assert!(
            plan.save_with(|| panic!("must not save stale draft"))
                .is_err()
        );
        assert_eq!(catalog::load(&path).unwrap(), changed);
    }
}
