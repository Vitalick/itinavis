use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io::{self, Read};
use std::path::Path;

const LEGACY: &str = "itinavis-preferences-v1";
const FORMAT: &str = "itinavis-preferences-v2";
// The keyring can hold 64 encrypted identities of up to 64 KiB each as JSON byte arrays.
const MAX_SIZE: u64 = 28 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Backup {
    format: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    preferences: Map<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub installed: BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<State>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub servers: Option<remote::ServerBackup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keys: Option<remote::KeyBackup>,
}

// The same allowlist controls which fields leave the machine and which ones
// can replace the draft. Profile ids, migration data and file associations stay local.
impl Part {
    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Interface => &[
                "language",
                "appearance",
                "editor",
                "bars",
                "buttons",
                "command",
                "legacy_pane_keys",
                "show_tabs",
                "tab_bar",
                "confirm_close_tab",
                "confirm_close_window",
                "confirm_quit",
                "confirm_saved_broadcast",
            ],
            Self::Startup => &[
                "startup",
                "startup_folders",
                "configured",
                "ask_at_start",
                "restore_layout",
            ],
            Self::Panes => &[
                "options",
                "pane_overrides",
                "icon_rules",
                "columns",
                "pane_columns",
            ],
            Self::Viewers => &["viewers"],
            Self::Transfers => &["transfer", "serial"],
            Self::Terminal => &[
                "scheme",
                "terminal_font",
                "terminal_font_size",
                "terminal_style",
                "terminal_profiles",
                "terminal_encodings",
                "terminal_bell",
                "terminal_scroll_speed",
            ],
            Self::Plugins | Self::Servers | Self::Keys => &[],
        }
    }
}

fn fields(parts: &BTreeSet<Part>) -> impl Iterator<Item = &'static str> + '_ {
    parts.iter().flat_map(|part| part.fields().iter().copied())
}

impl Backup {
    pub(super) fn servers(servers: remote::ServerBackup) -> Self {
        Self {
            format: FORMAT.into(),
            preferences: Map::new(),
            installed: BTreeSet::new(),
            plugins: None,
            servers: Some(servers),
            keys: None,
        }
    }

    pub(super) fn new(
        settings: &Settings,
        parts: &BTreeSet<Part>,
        plugins: Option<State>,
    ) -> io::Result<Self> {
        let mut preferences = Map::new();
        if fields(parts).next().is_some() {
            let mut value = serde_json::to_value(settings)?;
            let source = value.as_object_mut().ok_or(io::ErrorKind::InvalidData)?;
            for key in fields(parts) {
                if let Some(value) = source.remove(key) {
                    preferences.insert(key.into(), value);
                }
            }
            if let Some(Value::Object(viewers)) = preferences.get_mut("viewers") {
                viewers.insert("external".into(), false.into());
            }
        }
        let installed = if plugins.is_some() {
            itinavis_plugins::registry()
                .entries()
                .iter()
                .filter(|entry| entry.configurable())
                .map(|entry| entry.id.clone())
                .collect()
        } else {
            BTreeSet::new()
        };
        let error = |key| io::Error::other(label(key));
        let servers = parts
            .contains(&Part::Servers)
            .then(remote::ServerBackup::export)
            .transpose()
            .map_err(error)?;
        let keys = parts
            .contains(&Part::Keys)
            .then(remote::KeyBackup::export)
            .transpose()
            .map_err(error)?;
        Ok(Self {
            format: FORMAT.into(),
            preferences,
            installed,
            plugins,
            servers,
            keys,
        })
    }

    pub(super) fn write(&self, path: &Path) -> io::Result<()> {
        let data = if self.keys.is_some() {
            serde_json::to_vec(self)?
        } else {
            serde_json::to_vec_pretty(self)?
        };
        if data.len() as u64 > MAX_SIZE {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        itinavis_config::write_config(path, &data)
    }

    pub(super) fn load(path: &Path) -> io::Result<Self> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(MAX_SIZE + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_SIZE {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let mut data: Self = serde_json::from_slice(&bytes)?;
        match data.format.as_str() {
            LEGACY if data.keys.is_none() && data.servers.is_none() && data.plugins.is_some() => {
                // v1 always contained the complete settings object, including local-only fields.
                let old: Settings =
                    serde_json::from_value(Value::Object(std::mem::take(&mut data.preferences)))?;
                data.preferences = serde_json::from_value(serde_json::to_value(old)?)?;
            }
            FORMAT => {}
            _ => return Err(io::ErrorKind::Unsupported.into()),
        }
        if !Part::ALL.iter().any(|part| data.contains(*part)) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(data)
    }

    pub(super) fn contains(&self, part: Part) -> bool {
        match part {
            Part::Plugins => self.plugins.is_some(),
            Part::Servers => self.servers.is_some(),
            Part::Keys => self.keys.as_ref().is_some_and(|keys| keys.len() > 0),
            _ => part
                .fields()
                .iter()
                .any(|key| self.preferences.contains_key(*key)),
        }
    }

    pub(super) fn adapt(
        &mut self,
        here: &Settings,
        parts: &BTreeSet<Part>,
    ) -> io::Result<Settings> {
        if fields(parts).next().is_none() {
            return Ok(here.clone());
        }
        let mut value = serde_json::to_value(here)?;
        let current = value.as_object_mut().ok_or(io::ErrorKind::InvalidData)?;
        for key in fields(parts) {
            // Empty pane overrides and startup folders are omitted by Settings' serializer.
            if let Some(value) = self.preferences.remove(key) {
                current.insert(key.into(), value);
            } else {
                current.remove(key);
            }
        }
        let mut next: Settings = serde_json::from_value(value)?;
        next.read_error.clone_from(&here.read_error);
        next.viewers.external = here.viewers.external;
        if next
            .startup_folders
            .paths
            .iter()
            .any(|p| !p.as_os_str().is_empty() && !p.is_absolute())
        {
            next.startup_folders.clone_from(&here.startup_folders);
        }
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::{Backup, FORMAT, LEGACY, Part, Settings, State};
    use serde_json::json;

    #[test]
    fn legacy_backups_offer_only_the_original_sections_and_apply_selectively() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("v1.json");
        let mut here = Settings::default();
        here.startup_profile = Some(42);
        let mut old = here.clone();
        old.startup_profile = Some(144);
        old.buttons = !here.buttons;
        old.options.compact = !here.options.compact;
        let backup =
            json!({"format":LEGACY,"preferences":old,"installed":[],"plugins":State::default()});
        std::fs::write(&path, serde_json::to_vec(&backup).unwrap()).unwrap();
        let mut data = Backup::load(&path).unwrap();
        assert!(data.contains(Part::Interface) && data.contains(Part::Plugins));
        assert!(!data.contains(Part::Keys) && !data.contains(Part::Servers));
        let next = data.adapt(&here, &[Part::Panes].into()).unwrap();
        assert_eq!(next.buttons, here.buttons);
        assert_eq!(next.startup_profile, Some(42));
        assert_eq!(next.options.compact, old.options.compact);
    }

    #[test]
    fn terminal_backup_includes_alerts_font_and_scroll_speed() {
        let here = Settings::default();
        let mut old = here.clone();
        old.terminal_bell = crate::terminal::Bell::Off;
        old.terminal_scroll_speed = crate::terminal::ScrollSpeed::Percent(75);
        old.terminal_font = Some("Example Mono".into());
        old.terminal_font_size = 23;
        let parts = [Part::Terminal].into();
        let mut data = Backup::new(&old, &parts, None).unwrap();
        let next = data.adapt(&here, &parts).unwrap();
        assert_eq!(next.terminal_font, old.terminal_font);
        assert_eq!(next.terminal_font_size, old.terminal_font_size);
        assert!(next.terminal_bell == old.terminal_bell);
        assert_eq!(next.terminal_scroll_speed, old.terminal_scroll_speed);
    }

    #[test]
    fn omitted_sections_are_absent_and_untouched_even_when_present_in_the_file() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("subset.json");
        let mut here = Settings::default();
        here.startup_profile = Some(42);
        let mut old = here.clone();
        old.transfer.rate_kib = 750;
        old.command = !here.command;
        let parts = [Part::Transfers, Part::Interface].into();
        Backup::new(&old, &parts, None)
            .unwrap()
            .write(&path)
            .unwrap();
        let mut subset = Backup::load(&path).unwrap();
        for part in Part::ALL {
            assert_eq!(subset.contains(part), parts.contains(&part));
        }
        let next = subset.adapt(&here, &[Part::Transfers].into()).unwrap();
        assert_eq!(next.transfer.rate_kib, 750);
        assert_eq!(next.command, here.command);
        assert_eq!(next.startup_profile, here.startup_profile);
    }

    #[test]
    fn empty_or_unrecognised_archives_are_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("bad.json");
        for bad in [
            json!({"format":FORMAT}),
            json!({"format":FORMAT,"keys":[]}),
            json!({"format":"future","plugins":State::default()}),
            json!({"format":LEGACY,"preferences":{}}),
        ] {
            std::fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
            assert!(Backup::load(&path).is_err());
        }
    }
}
