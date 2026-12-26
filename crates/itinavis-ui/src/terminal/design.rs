//! Server profiles may reference a saved design by name or use individual overrides.
use super::*;
mod editor;
mod font_panel;
mod presets;
pub(crate) use editor::{Editor, Scope, open};
use itinavis_terminal::TextOptions;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Cursor {
    #[default]
    Block,
    Underline,
    Bar,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Options {
    pub text: TextOptions,
    pub cursor: Cursor,
    pub blink_cursor: bool,
    pub smooth: bool,
    pub ligatures: bool,
    pub copy_style: bool,
    pub character_spacing: u16,
    pub line_spacing: u16,
    pub image: Option<PathBuf>,
    pub solid_colors: bool,
    pub encoding: encoding::Encoding,
    pub opacity: u8,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            text: TextOptions::default(),
            cursor: Cursor::Block,
            blink_cursor: false,
            smooth: true,
            ligatures: false,
            copy_style: false,
            character_spacing: 100,
            line_spacing: 100,
            image: None,
            solid_colors: false,
            encoding: Default::default(),
            opacity: 35,
        }
    }
}

impl Options {
    pub(crate) fn valid(&self) -> bool {
        (80..=200).contains(&self.character_spacing)
            && (75..=200).contains(&self.line_spacing)
            && self.opacity <= 100
            && self.text.background_opacity <= 100
            && [self.text.cursor, self.text.selection, self.text.bold_color]
                .into_iter()
                .flatten()
                .all(|c| c <= 0xffffff)
            && self
                .image
                .as_ref()
                .is_none_or(|p| p.as_os_str().len() <= 4096)
    }

    pub(super) fn wallpaper(&self) -> Option<impl IntoElement + use<>> {
        let path = self.image.as_ref()?;
        (self.opacity > 0 && supported_image(path)).then(|| {
            img(path.clone())
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .opacity(f32::from(self.opacity) / 100.)
        })
    }
}

fn supported_image(path: &Path) -> bool {
    path.is_absolute()
        && !path.to_string_lossy().starts_with("\\\\")
        && !path.to_string_lossy().starts_with("//")
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "webp"
                )
            })
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Style {
    pub options: Options,
    pub face: Face,
    pub colors: PaletteOverrides,
}

impl Options {
    // The portable solid backdrop remains independent of the base fill.
    pub(super) fn surface(&self, mut colors: PaletteOverrides) -> PaletteOverrides {
        if self.solid_colors {
            let base = colors.background.unwrap_or(0xffffff).to_be_bytes();
            let rose = 0xf1d8dd_u32.to_be_bytes();
            let alpha = u32::from(self.opacity);
            colors.background = Some(u32::from_be_bytes(std::array::from_fn(|i| {
                ((u32::from(base[i]) * (100 - alpha) + u32::from(rose[i]) * alpha + 50) / 100) as u8
            })));
        }
        colors
    }
}

impl Style {
    pub(crate) fn valid(&self) -> bool {
        self.options.valid()
            && (1..=1000).contains(&self.face.weight)
            && self
                .colors
                .foreground
                .iter()
                .chain(&self.colors.background)
                .chain(self.colors.ansi.iter().flatten())
                .all(|v| *v <= 0xffffff)
    }
}

// A missing entry inherits a factory profile. A null value explicitly removes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Profiles(BTreeMap<String, Option<Design>>);

impl std::ops::Deref for Profiles {
    type Target = BTreeMap<String, Option<Design>>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for Profiles {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Design {
    #[serde(
        serialize_with = "crate::settings::write_scheme",
        deserialize_with = "crate::settings::read_scheme"
    )]
    pub scheme: Scheme,
    pub family: Option<String>,
    #[serde(deserialize_with = "crate::settings::read_terminal_font_size")]
    pub size: u16,
    pub style: Style,
}

impl Design {
    pub(crate) fn application(settings: &Settings) -> Self {
        Self {
            scheme: settings.scheme,
            family: settings.terminal_font.clone(),
            size: settings.terminal_font_size,
            style: settings.terminal_style.clone(),
        }
    }

    pub(crate) fn apply(&self, settings: &mut Settings) {
        settings.scheme = self.scheme;
        settings.terminal_font.clone_from(&self.family);
        settings.terminal_font_size = self.size;
        settings.terminal_style.clone_from(&self.style);
    }

    fn appearance(&self, cx: &App) -> Appearance {
        Appearance::new(
            self.family.as_deref(),
            FontSize::default().with_application(self.size),
            Some(self.style.face),
            self.style.colors,
            cx,
        )
        .with_options(Some(&self.style.options))
    }
}

impl Shell {
    pub(crate) fn design(&self) -> Design {
        Design {
            scheme: self.scheme,
            family: self.appearance.family.as_ref().map(ToString::to_string),
            size: self.appearance.size.pixels(),
            style: Style {
                face: self.appearance.face,
                colors: self.appearance.colors,
                options: Options {
                    encoding: self.encoding(),
                    ..self.appearance.options.clone()
                },
            },
        }
    }

    pub(crate) fn apply_design(&mut self, design: &Design, cx: &mut Context<Self>) {
        let mut next = design.appearance(cx);
        next.size = self.appearance.size.with_tab_size(design.size);
        next.profile_font = self.appearance.profile_font || next.family != self.appearance.family;
        next.profile_face = self.appearance.profile_face || next.face != self.appearance.face;
        next.profile_options =
            self.appearance.profile_options || next.options != self.appearance.options;
        self.scheme = design.scheme;
        self.tab_encoding = None;
        self.appearance = next;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Cursor, Design, Settings, presets};

    #[test]
    fn named_profiles_round_trip_and_keep_independent_copies() {
        let mut settings = Settings::default();
        settings.terminal_font_size = 17;
        let mut design = presets::choices(&Design::application(&settings))[0]
            .1
            .clone();
        design.style.options.cursor = Cursor::Underline;
        design.style.options.smooth = false;
        design.style.options.character_spacing = 115;
        design.style.options.text.blink = true;
        settings
            .terminal_profiles
            .insert("Shell".into(), Some(design.clone()));
        design.apply(&mut settings);
        settings.terminal_style.options.cursor = Cursor::Bar;
        let mut value = serde_json::to_value(&settings).unwrap();
        let loaded: Settings = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(loaded.terminal_profiles["Shell"], Some(design));
        assert_eq!(loaded.terminal_style.options.cursor, Cursor::Bar);
        assert_eq!(loaded.terminal_font_size, 17);
        value["terminal_profiles"]["Shell"]["style"]["options"]["line_spacing"] = 0.into();
        assert!(serde_json::from_value::<Settings>(value).is_err());
    }
}
