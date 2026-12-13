mod palette;
use crate::view::{Environment, WorkMode};
use itinavis_files_ui::{Navigation, PaneOptions};
use itinavis_terminal::Scheme;

use gpui_kit::{
    App, Window,
    component::{Theme, ThemeMode},
};
#[cfg(not(test))]
pub(super) use itinavis_config::config_file;
pub(super) use itinavis_config::{read_json, write_json};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{fs, io, path::Path};

// Give each test an isolated profile, including when it reopens the desktop.
#[cfg(test)]
pub(super) fn config_file(name: &str) -> io::Result<std::path::PathBuf> {
    thread_local! {
        static ROOT: tempfile::TempDir = tempfile::tempdir().unwrap();
    }
    Ok(ROOT.with(|dir| dir.path().join(name)))
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }
    pub fn apply(self, window: &mut Window, cx: &mut App) {
        match self {
            Self::System => Theme::sync_system_appearance(Some(window), cx),
            Self::Light => Theme::change(ThemeMode::Light, Some(window), cx),
            Self::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
        }
        // A mode change reloads the toolkit defaults, including in system mode.
        Theme::update(cx, palette::apply);
    }
}

const VERSION: u32 = 1;

// Decodes to one of the supported constants without borrowing the JSON input.
type Language = &'static str;

#[derive(Serialize, Deserialize)]
struct Document<T> {
    version: u32,
    #[serde(flatten)]
    preferences: T,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub options: PaneOptions,
    pub startup: Environment,
    pub configured: bool,
    #[serde(serialize_with = "write_scheme", deserialize_with = "read_scheme")]
    pub scheme: Scheme,
    pub serial: bool,
    pub buttons: bool,
    pub command: bool,
    #[serde(deserialize_with = "read_language")]
    pub language: Language,
    pub appearance: Appearance,
    #[serde(skip)]
    pub read_error: Option<String>,
}

fn supported(locale: &str) -> Option<Language> {
    let base = locale.split(['-', '_']).next()?;
    ["en", "ru"]
        .into_iter()
        .find(|lang| lang.eq_ignore_ascii_case(base))
}

fn read_language<'de, D: Deserializer<'de>>(input: D) -> Result<Language, D::Error> {
    supported(&String::deserialize(input)?)
        .ok_or_else(|| serde::de::Error::custom("unsupported language"))
}

fn write_scheme<S: Serializer>(scheme: &Scheme, output: S) -> Result<S::Ok, S::Error> {
    output.serialize_str(scheme.key())
}

fn read_scheme<'de, D: Deserializer<'de>>(input: D) -> Result<Scheme, D::Error> {
    let key = String::deserialize(input)?;
    Scheme::ALL
        .into_iter()
        .find(|s| s.key() == key)
        .ok_or_else(|| serde::de::Error::custom("unsupported terminal scheme"))
}

impl Settings {
    pub fn read() -> Self {
        match config_file("appearance").and_then(|path| Self::load(&path)) {
            Ok((settings, _)) => settings,
            // An unreadable profile is not a new profile. Keep the file intact.
            Err(error) => Self {
                read_error: Some(error.to_string()),
                configured: true,
                ..Self::legacy("")
            },
        }
    }

    fn load(path: &Path) -> io::Result<(Self, Option<String>)> {
        let saved = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Self::legacy(""), None)),
            Err(e) => return Err(e),
        };
        if saved.lines().next().and_then(supported).is_some() {
            return Ok((Self::legacy(&saved), Some(saved)));
        }
        let document: Document<serde_json::Value> = serde_json::from_str(&saved)?;
        if document.version != VERSION {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("appearance v{}", document.version),
            ));
        }
        Ok((serde_json::from_value(document.preferences)?, None))
    }

    fn legacy(saved: &str) -> Self {
        let mut lines = saved.lines();
        let language = lines
            .next()
            .and_then(supported)
            .or_else(|| sys_locale::get_locales().find_map(|s| supported(&s)))
            .unwrap_or("en");
        let appearance = match lines.next() {
            Some("light") => Appearance::Light,
            Some("dark") => Appearance::Dark,
            _ => Appearance::System,
        };
        let dual = lines.next() == Some("dual");
        let mut settings = Self {
            startup: Environment::default(),
            configured: false,
            scheme: Scheme::default(),
            buttons: lines.next() != Some("no_buttons"),
            command: lines.next() != Some("no_command"),
            options: PaneOptions {
                compact: lines.next() == Some("compact"),
                show_hidden: lines.next() != Some("no_dots"),
                exact_bytes: lines.next() == Some("bytes"),
                ..PaneOptions::default()
            },
            serial: lines.next() == Some("serial"),
            language,
            appearance,
            read_error: None,
        };
        let mode = lines.next();
        settings.configured = matches!(mode, Some("files" | "ssh" | "both"));
        settings.startup = Environment {
            mode: match mode {
                Some("ssh") => WorkMode::Ssh,
                Some("both") => WorkMode::Both,
                _ => WorkMode::Files,
            },
            navigation: match lines.next() {
                Some("tree") => Navigation::Tree,
                Some("columns") => Navigation::Columns,
                _ => Navigation::Panels,
            },
            dual,
        };
        settings.scheme = Scheme::from_key(lines.next().unwrap_or_default());
        settings
    }

    pub fn save(&self) -> io::Result<()> {
        if let Some(error) = &self.read_error {
            return Err(io::Error::other(error.clone()));
        }
        let path = config_file("appearance")?;
        // Check the file again before replacing it. An older window may still be open.
        if let (_, Some(legacy)) = Self::load(&path)? {
            itinavis_config::write_config(&path.with_extension("bak"), legacy.as_bytes())?;
        }
        write_json(
            &path,
            &Document {
                version: VERSION,
                preferences: self,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_workflow_preserves_navigation_and_terminal_preferences() {
        let mut settings = Settings::read();
        assert!(settings.read_error.is_none());
        assert!(settings.options.show_hidden && settings.options.selection.dim_hidden);
        assert!(!settings.options.show_system);
        assert!(!settings.configured);
        assert!(!config_file("appearance").unwrap().exists());
        settings.save().unwrap();
        assert!(!Settings::read().configured);
        settings.configured = true;
        for mode in [WorkMode::Files, WorkMode::Ssh, WorkMode::Both] {
            for navigation in [Navigation::Panels, Navigation::Tree, Navigation::Columns] {
                for dual in [false, true] {
                    settings.startup = Environment {
                        mode,
                        navigation,
                        dual,
                    };
                    for scheme in Scheme::ALL {
                        settings.scheme = scheme;
                        let restored: Settings =
                            serde_json::from_value(serde_json::to_value(&settings).unwrap())
                                .unwrap();
                        assert!(restored.configured);
                        assert_eq!(restored.startup, settings.startup);
                        assert_eq!(restored.scheme, scheme);
                    }
                }
            }
        }
    }

    #[test]
    fn legacy_appearance_and_pane_preferences_round_trip() {
        let path = config_file("appearance").unwrap();
        fs::write(&path, "ru-RU\ndark\n").unwrap();
        let mut settings = Settings::read();
        assert_eq!(settings.language, "ru");
        assert_eq!(settings.appearance.key(), "dark");
        assert!(
            !settings.startup.dual
                && !settings.configured
                && settings.command
                && settings.buttons
                && settings.options.show_hidden
        );
        settings.startup.dual = true;
        settings.startup.navigation = Navigation::Columns;
        settings.startup.mode = WorkMode::Both;
        settings.configured = true;
        settings.scheme = Scheme::Amber;
        settings.serial = true;
        settings.command = false;
        settings.buttons = false;
        settings.options.compact = true;
        settings.options.exact_bytes = true;
        settings.options.show_hidden = false;
        settings.options.show_system = true;
        settings.options.parent_at_root = true;
        settings.options.left_to_root = true;
        settings.options.brackets = true;
        settings.options.selection.dim_hidden = false;
        settings.options.selection.cursor.mono = true;
        settings.options.selection.marked.weight = itinavis_files_ui::Weight::Normal;
        settings.options.selection.both.ink = itinavis_files_ui::Ink::Muted;
        settings.save().unwrap();
        let restored = Settings::read();
        assert!(restored.read_error.is_none());
        assert!(restored.configured && restored.serial && !restored.command && !restored.buttons);
        assert_eq!(restored.startup, settings.startup);
        assert_eq!(restored.scheme, Scheme::Amber);
        assert_eq!(restored.options, settings.options);
    }

    #[test]
    fn migration_waits_for_save_and_keeps_the_original_bytes() {
        let path = config_file("appearance").unwrap();
        let backup = path.with_extension("bak");
        let legacy = "en\r\nlight\r\ndual\r\nno_buttons\r\nno_command\r\ncompact\r\nno_dots\r\nbytes\r\nserial\r\nssh\r\ntree\r\nterminal_green";
        fs::write(&path, legacy).unwrap();
        let mut settings = Settings::read();
        assert!(settings.configured && settings.startup.dual && settings.serial);
        assert_eq!(settings.startup.mode, WorkMode::Ssh);
        assert_eq!(settings.startup.navigation, Navigation::Tree);
        assert_eq!(settings.scheme, Scheme::Green);
        assert!(settings.options.compact && settings.options.exact_bytes);
        assert!(!settings.options.show_hidden && !settings.buttons && !settings.command);
        assert!(!backup.exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), legacy);
        settings.save().unwrap();
        let json = read_json::<serde_json::Value>(&path).unwrap();
        assert_eq!(json["version"], VERSION);
        assert!(json.get("read_error").is_none());
        assert!(Settings::read().configured);
        settings.options.show_hidden = true;
        settings.save().unwrap();
        assert_eq!(fs::read_to_string(&backup).unwrap(), legacy);
        assert!(Settings::read().options.show_hidden);
    }

    #[test]
    fn failed_backup_leaves_legacy_file_untouched() {
        let path = config_file("appearance").unwrap();
        fs::write(&path, "en\nlight").unwrap();
        fs::create_dir(path.with_extension("bak")).unwrap();
        assert!(Settings::read().save().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "en\nlight");
    }

    #[test]
    fn corrupt_or_newer_settings_are_not_overwritten_by_any_window() {
        let path = config_file("appearance").unwrap();
        let old = Settings::read();
        for saved in [r#"{"version":42,"future":true}"#, "{", "unknown", ""] {
            fs::write(&path, saved).unwrap();
            let settings = Settings::read();
            assert!(settings.configured && settings.read_error.is_some());
            assert!(settings.save().is_err());
            assert!(old.save().is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), saved);
        }
    }
}
