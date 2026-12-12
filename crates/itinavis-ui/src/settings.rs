mod palette;

use gpui_kit::{
    App, Window,
    component::{Theme, ThemeMode},
};
use std::{fs, io, path::PathBuf};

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
    pub dual: bool,
    pub serial: bool,
    pub buttons: bool,
    pub command: bool,
    pub language: &'static str,
    pub appearance: Appearance,
}

fn settings_file() -> io::Result<PathBuf> {
    dirs::config_dir()
        .map(|p| p.join("Itinavis").join("appearance"))
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
}

fn supported(locale: &str) -> Option<&'static str> {
    let base = locale.split(['-', '_']).next()?;
    ["en", "ru"]
        .into_iter()
        .find(|lang| lang.eq_ignore_ascii_case(base))
}

impl Settings {
    pub fn read() -> Self {
        let saved = if cfg!(test) {
            String::new()
        } else {
            settings_file()
                .and_then(fs::read_to_string)
                .unwrap_or_default()
        };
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
        Self {
            dual: lines.next() == Some("dual"),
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
        }
    }
    pub fn save(&self) -> io::Result<()> {
        let path = settings_file()?;
        fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        fs::write(path, self.encode())
    }

    fn encode(&self) -> String {
        [
            self.language,
            self.appearance.key(),
            if self.dual { "dual" } else { "single" },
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
        ]
        .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_appearance_and_pane_preferences_round_trip() {
        let mut settings = Settings::parse("ru-RU\ndark\n");
        assert_eq!(settings.language, "ru");
        assert_eq!(settings.appearance.key(), "dark");
        assert!(
            !settings.dual
                && settings.command
                && settings.buttons
                && settings.options.show_dotfiles
        );
        settings.dual = true;
        settings.serial = true;
        settings.command = false;
        settings.buttons = false;
        settings.options.compact = true;
        settings.options.exact_bytes = true;
        settings.options.show_dotfiles = false;
        let restored = Settings::parse(&settings.encode());
        assert!(restored.dual && restored.serial && !restored.command && !restored.buttons);
        assert!(
            restored.options.compact
                && restored.options.exact_bytes
                && !restored.options.show_dotfiles
        );
    }
}
