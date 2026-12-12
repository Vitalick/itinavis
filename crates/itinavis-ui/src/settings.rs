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
        let saved = settings_file()
            .and_then(fs::read_to_string)
            .unwrap_or_default();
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
            language,
            appearance,
        }
    }
    pub fn save(&self) -> io::Result<()> {
        let path = settings_file()?;
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(
            path,
            format!("{}\n{}\n", self.language, self.appearance.key()),
        )
    }
}
