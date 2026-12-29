mod palette;
mod paths;
use crate::view::{Environment, WorkMode};
use itinavis::PaneId;
use itinavis_files_ui::{Navigation, PaneOptions};
use itinavis_terminal::Scheme;
pub(crate) use paths::{bookmark_key, saved_local_path, valid_program_path};

use gpui_kit::{
    App, Window,
    component::{Theme, ThemeMode},
};
#[cfg(not(test))]
pub(super) use itinavis_config::config_file;
pub(super) use itinavis_config::{read_json, write_json};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
#[cfg(test)]
use std::fs;
use std::{collections::BTreeMap, io, path::Path};

// Give each test an isolated profile, including when it reopens the desktop.
#[cfg(test)]
pub(super) fn config_file(name: &str) -> io::Result<std::path::PathBuf> {
    thread_local! {
        static ROOT: tempfile::TempDir = tempfile::tempdir().unwrap();
    }
    Ok(ROOT.with(|dir| dir.path().join(name)))
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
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
            Self::System => "theme.system",
            Self::Light => "theme.light",
            Self::Dark => "theme.dark",
        }
    }
    pub fn opposite(is_dark: bool) -> Self {
        if is_dark { Self::Light } else { Self::Dark }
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

    pub fn preview(self, window: &Window) -> Theme {
        let mode = match self {
            Self::System => window.appearance().into(),
            Self::Light => ThemeMode::Light,
            Self::Dark => ThemeMode::Dark,
        };
        let mut theme = Theme::default();
        theme.mode = mode;
        palette::apply(&mut theme);
        theme
    }
}

const VERSION: u32 = 1;

// Decodes to one of the supported constants without borrowing the JSON input.
type Language = &'static str;

// GPUI's built-in controls use the full Simplified Chinese locale.
pub(crate) const LANGUAGES: [(&str, Language); 3] = [
    ("settings.english", "en"),
    ("settings.russian", "ru"),
    ("settings.chinese", "zh-CN"),
];

#[derive(Serialize, Deserialize)]
struct Document<T> {
    version: u32,
    #[serde(flatten)]
    preferences: T,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TabBar {
    pub bottom: bool,
    pub hide_single: bool,
    pub width: TabWidth,
    pub double_click: DoubleClick,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabWidth {
    #[default]
    Equal,
    Fixed,
    Title,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoubleClick {
    #[default]
    #[serde(alias = "none")]
    Rename,
    #[serde(rename = "ignore")]
    None,
    Close,
    Duplicate,
    Move,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(default)]
    pub bars: crate::menus::Bars,
    #[serde(default)]
    pub columns: itinavis_files_ui::ColumnSettings,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pane_columns: BTreeMap<PaneId, itinavis_files_ui::ColumnSettings>,
    #[serde(default)]
    pub imported: crate::migration::Saved,
    pub options: PaneOptions,
    #[serde(default)]
    pub icon_rules: Vec<itinavis_files_ui::IconRule>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pane_overrides: BTreeMap<PaneId, PaneOptions>,
    pub startup: Environment,
    #[serde(default, skip_serializing_if = "crate::startup::Folders::is_default")]
    pub startup_folders: crate::startup::Folders,
    pub configured: bool,
    #[serde(default = "enabled")]
    pub automatic_update_checks: bool,
    #[serde(default)]
    pub ask_at_start: bool,
    #[serde(default)]
    pub startup_profile: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_ssh_user: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_ssh_key: String,
    #[serde(default)]
    pub viewers: itinavis_viewer::document::Rules,
    #[serde(default)]
    pub editor: crate::editor::EditorAppearance,
    #[serde(serialize_with = "write_scheme", deserialize_with = "read_scheme")]
    pub scheme: Scheme,
    #[serde(default)]
    pub terminal_font: Option<String>,
    #[serde(
        default = "default_terminal_font_size",
        deserialize_with = "read_terminal_font_size"
    )]
    pub terminal_font_size: u16,
    #[serde(default, deserialize_with = "read_style")]
    pub terminal_style: crate::terminal::design::Style,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "read_profiles"
    )]
    pub terminal_profiles: crate::terminal::design::Profiles,
    #[serde(default = "crate::terminal::encoding::defaults")]
    pub terminal_encodings: crate::terminal::encoding::Menu,
    #[serde(default)]
    pub terminal_bell: crate::terminal::Bell,
    #[serde(default)]
    pub terminal_scroll_speed: crate::terminal::ScrollSpeed,
    pub serial: bool,
    #[serde(default)]
    pub transfer: TransferSettings,
    pub buttons: bool,
    pub command: bool,
    #[serde(default)]
    pub stagger_commands: bool,
    #[serde(default)]
    pub legacy_pane_keys: bool,
    #[serde(default = "enabled")]
    pub show_tabs: bool,
    #[serde(default)]
    pub tab_bar: TabBar,
    #[serde(default = "enabled")]
    pub confirm_close_tab: bool,
    #[serde(default = "enabled")]
    pub confirm_close_window: bool,
    #[serde(default = "enabled")]
    pub confirm_quit: bool,
    #[serde(default = "enabled")]
    pub confirm_saved_broadcast: bool,
    #[serde(default = "enabled")]
    pub restore_layout: bool,
    #[serde(deserialize_with = "read_language")]
    pub language: Language,
    pub appearance: Appearance,
    #[serde(skip)]
    pub read_error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Collision {
    #[default]
    Ask,
    Skip,
    Both,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TransferSettings {
    pub confirm_permanent_delete: bool,
    pub rate_kib: u32,
    pub collision: Collision,
    pub preserve_time: bool,
    pub preserve_attributes: bool,
    pub verify: bool,
    pub start_notice: bool,
    pub finish_notice: bool,
    pub sound: bool,
    pub sound_connected: bool,
    pub sound_disconnect: bool,
    pub sound_sync: bool,
    pub sound_error: bool,
    pub seconds: u8,
}

impl Default for TransferSettings {
    fn default() -> Self {
        Self {
            confirm_permanent_delete: true,
            rate_kib: 0,
            collision: Collision::Ask,
            preserve_time: false,
            preserve_attributes: false,
            verify: false,
            start_notice: true,
            finish_notice: true,
            sound: false,
            sound_connected: false,
            sound_disconnect: false,
            sound_sync: false,
            sound_error: false,
            seconds: 5,
        }
    }
}

fn enabled() -> bool {
    true
}

fn read_style<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<crate::terminal::design::Style, D::Error> {
    let style = crate::terminal::design::Style::deserialize(input)?;
    style
        .valid()
        .then_some(style)
        .ok_or_else(|| serde::de::Error::custom("invalid terminal appearance"))
}

fn read_profiles<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<crate::terminal::design::Profiles, D::Error> {
    let profiles = crate::terminal::design::Profiles::deserialize(input)?;
    if profiles.iter().any(|(name, p)| {
        name.trim().is_empty()
            || name.chars().count() > 80
            || name.contains(char::is_control)
            || p.as_ref().is_some_and(|p| !p.style.valid())
    }) {
        return Err(serde::de::Error::custom("invalid terminal profile"));
    }
    Ok(profiles)
}

fn default_terminal_font_size() -> u16 {
    crate::terminal::FontSize::system_default()
}

pub(crate) fn read_terminal_font_size<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<u16, D::Error> {
    let size = u16::deserialize(input)?;
    if crate::terminal::FontSize::RANGE.contains(&size) {
        Ok(size)
    } else {
        Err(serde::de::Error::custom("invalid terminal font size"))
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::legacy("")
    }
}

fn supported(locale: &str) -> Option<Language> {
    let base = locale.split(['-', '_', '.']).next()?;
    LANGUAGES.into_iter().map(|(_, code)| code).find(|code| {
        code.split('-')
            .next()
            .is_some_and(|lang| lang.eq_ignore_ascii_case(base))
    })
}

fn read_language<'de, D: Deserializer<'de>>(input: D) -> Result<Language, D::Error> {
    supported(&String::deserialize(input)?)
        .ok_or_else(|| serde::de::Error::custom("unsupported language"))
}

pub(crate) fn write_scheme<S: Serializer>(scheme: &Scheme, output: S) -> Result<S::Ok, S::Error> {
    if let Some((fg, bg)) = scheme.custom_rgb() {
        output.serialize_str(&format!("terminal_custom:{fg:06X}:{bg:06X}"))
    } else {
        output.serialize_str(scheme.key())
    }
}

pub(crate) fn read_scheme<'de, D: Deserializer<'de>>(input: D) -> Result<Scheme, D::Error> {
    let key = String::deserialize(input)?;
    if let Some(colors) = key.strip_prefix("terminal_custom:") {
        return colors
            .split_once(':')
            .and_then(|(fg, bg)| Scheme::custom(fg, bg))
            .ok_or_else(|| serde::de::Error::custom("invalid terminal colors"));
    }
    Scheme::ALL
        .into_iter()
        .find(|s| s.key() == key)
        .ok_or_else(|| serde::de::Error::custom("unsupported terminal scheme"))
}

impl Settings {
    pub(super) fn restore_import_fields(&mut self, old: Self) {
        self.options = old.options;
        self.pane_overrides = old.pane_overrides;
        self.columns = old.columns;
        self.pane_columns = old.pane_columns;
        self.bars.top = old.bars.top;
        self.bars.vertical = old.bars.vertical;
        self.buttons = old.buttons;
        self.command = old.command;
        self.show_tabs = old.show_tabs;
        self.imported = old.imported;
    }
    pub fn pane_options(&self, id: PaneId) -> PaneOptions {
        self.pane_overrides
            .get(&id)
            .copied()
            .unwrap_or(self.options)
    }

    pub fn columns_for(&self, id: PaneId) -> itinavis_files_ui::ColumnSettings {
        self.pane_columns.get(&id).unwrap_or(&self.columns).clone()
    }

    pub fn edit_columns(
        &mut self,
        pane: Option<PaneId>,
        edit: impl Fn(&mut itinavis_files_ui::ColumnSettings),
    ) {
        if let Some(id) = pane {
            edit(
                self.pane_columns
                    .entry(id)
                    .or_insert_with(|| self.columns.clone()),
            );
        } else {
            edit(&mut self.columns);
            self.pane_columns.values_mut().for_each(edit);
        }
        self.pane_columns.retain(|_, v| *v != self.columns);
    }

    // Apply just the edited field to all panes, retaining unrelated custom styles.
    pub fn edit_panes(&mut self, pane: Option<PaneId>, edit: impl Fn(&mut PaneOptions)) {
        if let Some(id) = pane {
            edit(self.pane_overrides.entry(id).or_insert(self.options));
        } else {
            edit(&mut self.options);
            self.pane_overrides.values_mut().for_each(edit);
        }
        self.pane_overrides.retain(|_, v| *v != self.options);
    }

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
        let saved = match itinavis_config::read_text(path) {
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
        // Migrate the old defaults once, independently of other formats.
        // With memory already enabled a saved YAML mode was a user choice.
        let old_defaults = document.preferences.get("viewers").is_some_and(|viewer| {
            viewer.get("last_modes").is_none()
                && viewer.get("remember").and_then(|v| v.as_bool()) == Some(false)
        });
        let mut settings: Self = serde_json::from_value(document.preferences)?;
        if old_defaults {
            settings.viewers.remember = true;
            for rule in &mut settings.viewers.formats {
                if rule.kind == itinavis_viewer::document::Kind::Yaml
                    && rule.mode == itinavis_viewer::document::Mode::Formatted
                {
                    rule.mode = itinavis_viewer::document::Mode::Source;
                }
            }
        }
        Ok((settings, None))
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
            pane_overrides: BTreeMap::new(),
            bars: Default::default(),
            columns: Default::default(),
            pane_columns: Default::default(),
            imported: Default::default(),
            legacy_pane_keys: false,
            show_tabs: true,
            tab_bar: TabBar::default(),
            confirm_close_tab: true,
            confirm_close_window: true,
            confirm_quit: true,
            confirm_saved_broadcast: true,
            restore_layout: true,
            startup: Environment::default(),
            startup_folders: Default::default(),
            configured: false,
            automatic_update_checks: true,
            ask_at_start: false,
            startup_profile: None,
            default_ssh_user: String::new(),
            default_ssh_key: String::new(),
            viewers: Default::default(),
            editor: Default::default(),
            scheme: Scheme::default(),
            terminal_font: None,
            terminal_style: Default::default(),
            terminal_profiles: Default::default(),
            terminal_encodings: crate::terminal::encoding::defaults(),
            terminal_font_size: default_terminal_font_size(),
            terminal_bell: Default::default(),
            terminal_scroll_speed: Default::default(),
            buttons: lines.next() != Some("no_buttons"),
            command: lines.next() != Some("no_command"),
            stagger_commands: false,
            icon_rules: Vec::new(),
            options: PaneOptions {
                compact: lines.next() == Some("compact"),
                show_hidden: lines.next() != Some("no_dots"),
                exact_bytes: lines.next() == Some("bytes"),
                ..PaneOptions::default()
            },
            serial: lines.next() == Some("serial"),
            transfer: TransferSettings::default(),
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
        if let Some(key) = lines.next() {
            settings.scheme = Scheme::from_key(key);
        }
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

    #[cfg(unix)]
    #[test]
    fn saved_local_paths_require_absolute_utf8_names() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        assert_eq!(saved_local_path(Path::new("/Данные")), Some("/Данные"));
        assert_eq!(saved_local_path(Path::new("relative")), None);
        assert_eq!(
            saved_local_path(Path::new(OsStr::from_bytes(b"/\xff"))),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn saved_local_paths_require_an_absolute_drive_path() {
        for path in [r"C:\data", r"\\?\C:\data"] {
            assert_eq!(saved_local_path(Path::new(path)), Some(path));
        }
        for path in [r"C:data", r"\\host\share", r"\\.\pipe\name"] {
            assert_eq!(saved_local_path(Path::new(path)), None);
        }
    }

    #[test]
    fn old_viewer_defaults_migrate_once_and_manual_choices_survive_restart() {
        use itinavis_viewer::document::{Kind, Mode};
        let path = config_file("appearance").unwrap();
        let mut old = Settings::default();
        old.viewers.remember = false;
        for rule in &mut old.viewers.formats {
            rule.mode = if rule.kind == Kind::Json {
                Mode::Both
            } else {
                Mode::Formatted
            };
        }
        let mut saved = serde_json::to_value(Document {
            version: VERSION,
            preferences: old,
        })
        .unwrap();
        saved["viewers"]
            .as_object_mut()
            .unwrap()
            .remove("last_modes");
        write_json(&path, &saved).unwrap();
        let mut next = Settings::read();
        assert!(next.viewers.remember);
        assert_eq!(
            next.viewers
                .formats
                .iter()
                .find(|r| r.kind == Kind::Json)
                .unwrap()
                .mode,
            Mode::Both
        );
        assert_eq!(
            next.viewers
                .formats
                .iter()
                .find(|r| r.kind == Kind::Yaml)
                .unwrap()
                .mode,
            Mode::Source
        );
        next.viewers.record_mode("yaml", Some(Mode::Formatted));
        next.viewers.record_mode("json", Some(Mode::Both));
        next.save().unwrap();
        let mut restored = Settings::read();
        assert_eq!(restored.viewers.last_mode("yaml"), Some(Mode::Formatted));
        assert_eq!(restored.viewers.last_mode("json"), Some(Mode::Both));
        restored.viewers.remember = false;
        for rule in &mut restored.viewers.formats {
            rule.mode = Mode::Formatted;
        }
        restored.save().unwrap();
        assert!(!Settings::read().viewers.remember);
    }

    #[test]
    fn existing_profiles_keep_their_startup_and_gain_tab_defaults() {
        let old = Settings {
            configured: true,
            startup: Environment {
                dual: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut json = serde_json::to_value(Document {
            version: 1,
            preferences: old,
        })
        .unwrap();
        for key in [
            "legacy_pane_keys",
            "show_tabs",
            "restore_layout",
            "confirm_close_tab",
            "confirm_close_window",
            "confirm_quit",
            "confirm_saved_broadcast",
            "stagger_commands",
        ] {
            json.as_object_mut().unwrap().remove(key);
        }
        write_json(&config_file("appearance").unwrap(), &json).unwrap();
        let restored = Settings::read();
        assert!(restored.read_error.is_none());
        assert!(restored.configured && restored.startup.dual);
        assert!(!restored.stagger_commands);
        assert!(restored.restore_layout && restored.show_tabs && !restored.legacy_pane_keys);
        assert!(
            restored.confirm_close_tab
                && restored.confirm_close_window
                && restored.confirm_quit
                && restored.confirm_saved_broadcast
        );
    }

    #[test]
    fn existing_completion_sound_does_not_enable_new_events() {
        let mut prefs: super::TransferSettings = serde_json::from_str(r#"{"sound":true}"#).unwrap();
        assert!(prefs.sound);
        assert!(!prefs.sound_connected && !prefs.sound_disconnect);
        assert!(!prefs.sound_sync && !prefs.sound_error);
        prefs.sound = false;
        prefs.sound_connected = true;
        prefs.sound_sync = true;
        let saved = serde_json::to_value(prefs).unwrap();
        let restored: super::TransferSettings = serde_json::from_value(saved).unwrap();
        assert!(restored.sound_connected && restored.sound_sync);
        assert!(!restored.sound && !restored.sound_error && !restored.sound_disconnect);
    }

    #[test]
    fn transfer_preferences_default_to_asking_and_never_remember_replacement() {
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old.as_object_mut().unwrap().remove("transfer");
        let mut prefs: Settings = serde_json::from_value(old).unwrap();
        assert!(prefs.transfer.collision == super::Collision::Ask);
        assert!(prefs.transfer.start_notice && prefs.transfer.finish_notice);
        assert_eq!(prefs.transfer.seconds, 5);
        assert_eq!(prefs.transfer.rate_kib, 0);
        prefs.transfer.rate_kib = 1024;
        prefs.transfer.collision = super::Collision::Both;
        prefs.transfer.verify = true;
        prefs.transfer.start_notice = false;
        prefs.transfer.sound = true;
        prefs.transfer.seconds = 10;
        let mut saved = serde_json::to_value(prefs).unwrap();
        let restored: Settings = serde_json::from_value(saved.clone()).unwrap();
        assert!(restored.transfer.collision == super::Collision::Both);
        assert!(restored.transfer.verify && restored.transfer.sound);
        assert!(!restored.transfer.start_notice && restored.transfer.finish_notice);
        assert_eq!(restored.transfer.seconds, 10);
        assert_eq!(restored.transfer.rate_kib, 1024);
        saved["transfer"]["collision"] = "replace".into();
        assert!(serde_json::from_value::<Settings>(saved).is_err());
    }

    #[test]
    fn pane_preferences_survive_global_edits_and_reopening() {
        let mut prefs = Settings::default();
        prefs.edit_panes(Some(2), |p| p.selection.cursor.mono = true);
        prefs.edit_panes(None, |p| p.compact = true);
        prefs.save().unwrap();
        let mut saved = Settings::read();
        assert!(saved.read_error.is_none());
        assert!(saved.pane_options(2).selection.cursor.mono);
        assert!(!saved.pane_options(1).selection.cursor.mono);
        assert!(saved.pane_options(2).compact && saved.pane_options(1).compact);
        saved.edit_panes(None, |p| p.selection.cursor.mono = false);
        assert!(saved.pane_overrides.is_empty());
    }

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
                    for scheme in Scheme::ALL
                        .into_iter()
                        .chain(Scheme::custom("ddddff", "111111"))
                    {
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
    fn simplified_chinese_accepts_system_variants_and_survives_restart() {
        for locale in ["zh", "zh_CN.UTF-8", "zh-CN", "ZH-Hans-CN", "zh-SG"] {
            assert_eq!(supported(locale), Some("zh-CN"));
        }
        let mut settings = Settings::legacy("zh_CN");
        assert_eq!(settings.language, "zh-CN");
        settings.configured = true;
        settings.save().unwrap();
        assert_eq!(Settings::read().language, "zh-CN");
        assert_eq!(supported("ru_RU"), Some("ru"));
        assert_eq!(supported("en-US"), Some("en"));
        assert_eq!(supported("other"), None);
    }

    #[test]
    fn legacy_appearance_and_pane_preferences_round_trip() {
        let path = config_file("appearance").unwrap();
        fs::write(&path, "ru-RU\ndark\n").unwrap();
        let mut settings = Settings::read();
        assert_eq!(settings.language, "ru");
        assert_eq!(settings.appearance.key(), "theme.dark");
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
