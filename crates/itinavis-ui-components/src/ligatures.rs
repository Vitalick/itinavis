use gpui_kit::{FontFeatureTag, FontFeatures};

/// Programming fonts may use either contextual alternates or standard ligatures.
pub fn ligature_features(enabled: bool) -> FontFeatures {
    let value = u32::from(enabled);
    FontFeatures::new([
        (FontFeatureTag::CALT, value),
        ("liga".parse().expect("valid OpenType tag"), value),
    ])
}
