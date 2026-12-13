mod palette;
use crate::view::{Environment, WorkMode};
use itinavis_files_ui::Navigation;
use itinavis_terminal::Scheme;

use gpui_kit::{
    App, Window,
    component::{Theme, ThemeMode},
};
#[cfg(not(test))]
pub(super) use itinavis_config::config_file;
pub(super) use itinavis_config::{read_json, write_json};
use std::{fs, io};

// Give each test an isolated profile, including when it reopens the desktop.
#[cfg(test)]
pub(super) fn config_file(name: &str) -> io::Result<std::path::PathBuf> {
    thread_local! {
        static ROOT: tempfile::TempDir = tempfile::tempdir().unwrap();
    }
    Ok(ROOT.with(|dir| dir.path().join(name)))
}

#[derive(Clone, Copy, Default)]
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

pub struct Settings {
    pub options: itinavis_files_ui::PaneOptions,
    pub startup: Environment,
    pub configured: bool,
    pub scheme: Scheme,
    pub serial: bool,
    pub buttons: bool,
    pub command: bool,
    pub language: &'static str,
    pub appearance: Appearance,
}

fn supported(locale: &str) -> Option<&'static str> {
    let base = locale.split(['-', '_']).next()?;
    ["en", "ru"]
        .into_iter()
        .find(|lang| lang.eq_ignore_ascii_case(base))
}

impl Settings {
    pub fn read() -> Self {
        let saved = config_file("appearance")
            .and_then(fs::read_to_string)
            .unwrap_or_default();
        Self::parse(&saved)
    }
    fn parse(saved: &str) -> Self {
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
            options: itinavis_files_ui::PaneOptions {
                compact: lines.next() == Some("compact"),
                show_dotfiles: lines.next() != Some("no_dots"),
                exact_bytes: lines.next() == Some("bytes"),
            },
            serial: lines.next() == Some("serial"),
            language,
            appearance,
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
        itinavis_config::write_config(&config_file("appearance")?, self.encode().as_bytes())
    }

    fn encode(&self) -> String {
        [
            self.language,
            self.appearance.key(),
            if self.startup.dual { "dual" } else { "single" },
            if self.buttons {
                "buttons"
            } else {
                "no_buttons"
            },
            if self.command {
                "command"
            } else {
                "no_command"
            },
            if self.options.compact {
                "compact"
            } else {
                "standard"
            },
            if self.options.show_dotfiles {
                "dots"
            } else {
                "no_dots"
            },
            if self.options.exact_bytes {
                "bytes"
            } else {
                "units"
            },
            if self.serial { "serial" } else { "parallel" },
            if self.configured {
                match self.startup.mode {
                    WorkMode::Files => "files",
                    WorkMode::Ssh => "ssh",
                    WorkMode::Both => "both",
                }
            } else {
                "pending"
            },
            match self.startup.navigation {
                Navigation::Panels => "panels",
                Navigation::Tree => "tree",
                Navigation::Columns => "columns",
            },
            self.scheme.key(),
        ]
        .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_workflow_preserves_navigation_and_terminal_preferences() {
        let mut settings = Settings::parse("");
        assert!(!Settings::parse(&settings.encode()).configured);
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
                        let restored = Settings::parse(&settings.encode());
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
        let mut settings = Settings::parse("ru-RU\ndark\n");
        assert_eq!(settings.language, "ru");
        assert_eq!(settings.appearance.key(), "dark");
        assert!(
            !settings.startup.dual
                && !settings.configured
                && settings.command
                && settings.buttons
                && settings.options.show_dotfiles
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
        settings.options.show_dotfiles = false;
        let restored = Settings::parse(&settings.encode());
        assert!(restored.configured && restored.serial && !restored.command && !restored.buttons);
        assert_eq!(restored.startup, settings.startup);
        assert_eq!(restored.scheme, Scheme::Amber);
        assert!(
            restored.options.compact
                && restored.options.exact_bytes
                && !restored.options.show_dotfiles
        );
    }
}
