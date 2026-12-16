//! File pane icon policy. Preferences carry only a small, normalized image,
//! so importing a rule never causes a file or network path to be opened.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{Frame, ImageFormat, ImageReader, RgbaImage};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::io::{Cursor, Read};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IconMode {
    #[default]
    System,
    ByType,
    Standard,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IconDetails {
    Both,
    Programs,
    Shortcuts,
    Neither,
}

impl IconDetails {
    pub(crate) fn allows(self, shortcut: bool) -> bool {
        matches!(self, Self::Both)
            || self
                == if shortcut {
                    Self::Shortcuts
                } else {
                    Self::Programs
                }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IconScale {
    Small,
    #[default]
    Normal,
    Large,
}

impl IconScale {
    pub fn apply(self, size: f32) -> f32 {
        size * match self {
            Self::Small => 0.8,
            Self::Normal => 1.,
            Self::Large => 1.2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IconOptions {
    pub mode: IconMode,
    pub local: IconDetails,
    pub network: IconDetails,
    pub removable: IconDetails,
    pub list: IconScale,
    pub tiles: IconScale,
    pub shortcuts: bool,
    // Older preferences used the hidden marker for both file attributes.
    pub system: Option<bool>,
}

impl Default for IconOptions {
    fn default() -> Self {
        Self {
            mode: IconMode::System,
            local: IconDetails::Both,
            network: IconDetails::Neither,
            removable: IconDetails::Neither,
            list: IconScale::Normal,
            tiles: IconScale::Normal,
            shortcuts: true,
            system: None,
        }
    }
}

impl PaneOptions {
    pub fn system_overlay(self) -> bool {
        self.icons.system.unwrap_or(self.hidden_overlay)
    }

    pub fn set_hidden_overlay(&mut self, value: bool) {
        self.icons.system.get_or_insert(self.hidden_overlay);
        self.hidden_overlay = value;
    }
}

impl IconOptions {
    pub fn size(self, edge: f32) -> f32 {
        if self.mode == IconMode::Hidden {
            0.
        } else if edge <= 1. {
            self.list.apply(edge)
        } else {
            self.tiles.apply(edge)
        }
    }
}

pub(super) fn shortcut(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["lnk", "url", "desktop", "alias", "appref-ms", "webloc"]
            .iter()
            .any(|suffix| ext.eq_ignore_ascii_case(suffix))
    })
}

const EDGE: u32 = 64;
const PIXELS: usize = (EDGE * EDGE * 4) as usize;

#[derive(Clone, Serialize, Deserialize)]
pub struct IconRule {
    pub folder: bool,
    pub pattern: String,
    #[serde(serialize_with = "write_image", deserialize_with = "read_image")]
    image: Arc<RenderImage>,
}

fn write_image<S: Serializer>(image: &RenderImage, output: S) -> Result<S::Ok, S::Error> {
    output.serialize_str(&STANDARD.encode(image.as_bytes(0).expect("one thumbnail frame")))
}

fn read_image<'de, D: Deserializer<'de>>(input: D) -> Result<Arc<RenderImage>, D::Error> {
    let encoded = String::deserialize(input)?;
    if encoded.len() != PIXELS.div_ceil(3) * 4 {
        return Err(serde::de::Error::custom("invalid icon size"));
    }
    let bytes = STANDARD.decode(encoded).map_err(serde::de::Error::custom)?;
    if bytes.len() != PIXELS {
        return Err(serde::de::Error::custom("invalid icon size"));
    }
    Ok(thumbnail(RgbaImage::from_raw(EDGE, EDGE, bytes).unwrap()))
}

fn thumbnail(image: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

impl IconRule {
    pub fn from_file(folder: bool, pattern: String, path: &Path) -> Option<Self> {
        let file = std::fs::File::open(path).ok()?;
        let limit = 4 * 1024 * 1024;
        let mut bytes = Vec::new();
        file.take(limit + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() > limit as usize {
            return None;
        }
        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        if !matches!(reader.format(), Some(ImageFormat::Ico | ImageFormat::Png)) {
            return None;
        }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(2048);
        limits.max_image_height = Some(2048);
        limits.max_alloc = Some(32 << 20);
        reader.limits(limits);
        let icon = reader.decode().ok()?.thumbnail(EDGE, EDGE).into_rgba8();
        let mut canvas = RgbaImage::new(EDGE, EDGE);
        image::imageops::overlay(
            &mut canvas,
            &icon,
            ((EDGE - icon.width()) / 2).into(),
            ((EDGE - icon.height()) / 2).into(),
        );
        for pixel in canvas.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Some(Self {
            folder,
            pattern,
            image: thumbnail(canvas),
        })
    }

    pub fn preview(&self) -> impl IntoElement + use<> {
        img(self.image.clone()).size_full()
    }

    fn matches(&self, path: &Path, folder: bool) -> bool {
        if self.folder != folder {
            return false;
        }
        if folder {
            let rule = Path::new(&self.pattern);
            return rule == path
                || (cfg!(windows)
                    && path.to_string_lossy().to_lowercase() == self.pattern.to_lowercase());
        }
        path.extension().is_some_and(|ext| {
            self.pattern.split([',', ';', ' ', '\t']).any(|item| {
                let item = item.trim_start_matches("*.").trim_start_matches('.');
                !item.is_empty() && ext.eq_ignore_ascii_case(item)
            })
        })
    }
}

impl FilePane {
    pub fn set_icon_rules(&mut self, rules: &[IconRule]) {
        self.icon_rules.clear();
        self.icon_rules.extend_from_slice(rules);
    }
    pub(super) fn custom_icon(&self, path: &Path, folder: bool) -> Option<&IconRule> {
        if self.folder.source.is_remote() || !self.folder.source.local_staging() {
            return None;
        }
        self.icon_rules
            .iter()
            .find(|rule| rule.matches(path, folder))
    }
}

#[cfg(test)]
mod tests {
    use super::{IconMode, IconOptions, IconRule, IconScale, PaneOptions, Path, RgbaImage};

    #[test]
    fn old_pane_options_keep_hidden_markers_and_get_safe_drive_defaults() {
        let options: PaneOptions = serde_json::from_str(r#"{"hidden_overlay":false}"#).unwrap();
        assert!(!options.hidden_overlay);
        assert!(!options.system_overlay());
        let mut separate = options;
        separate.set_hidden_overlay(true);
        assert!(separate.hidden_overlay && !separate.system_overlay());
        separate.icons.system = Some(true);
        separate.set_hidden_overlay(false);
        assert!(separate.system_overlay() && !separate.hidden_overlay);
        assert_eq!(options.icons, IconOptions::default());
        assert_eq!(options.icons.mode, IconMode::System);
        assert!(options.icons.local.allows(true));
        assert!(!options.icons.network.allows(false));
        assert!(!options.icons.removable.allows(true));
        let mut scaled = options.icons;
        scaled.list = IconScale::Small;
        scaled.tiles = IconScale::Large;
        assert_eq!(scaled.size(1.), 0.8);
        assert_eq!(scaled.size(4.5), 5.4);
        scaled.mode = IconMode::Hidden;
        assert_eq!(scaled.size(4.5), 0.);
    }

    #[test]
    fn custom_icons_are_portable_and_match_only_the_requested_items() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("icon.png");
        RgbaImage::from_pixel(40, 20, image::Rgba([1, 2, 3, 255]))
            .save(&path)
            .unwrap();
        let rule = IconRule::from_file(false, ".png, *.jpg;JPEG".into(), &path).unwrap();
        let encoded = serde_json::to_string(&rule).unwrap();
        assert!(!encoded.contains("icon.png"));
        drop(dir);
        let mut copy: IconRule = serde_json::from_str(&encoded).unwrap();
        assert_eq!(copy.image.as_bytes(0), rule.image.as_bytes(0));
        for file in ["file.JPG", "another.Png", "name.jpeg"] {
            assert!(copy.matches(Path::new(file), false));
            assert!(!copy.matches(Path::new(file), true));
        }
        assert!(!copy.matches(Path::new("not.jpg.txt"), false));
        copy.folder = true;
        copy.pattern = "folder/path".into();
        assert!(copy.matches(Path::new("folder/path"), true));
        assert!(!copy.matches(Path::new("folder/path/sub"), true));
        let mut json = serde_json::to_value(&copy).unwrap();
        json["image"] = "file:///some/icon".into();
        assert!(serde_json::from_value::<IconRule>(json).is_err());
    }
}
