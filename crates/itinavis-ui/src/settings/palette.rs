use gpui_kit::{Hsla, component::Theme, rgb};

/// Keep lists, previews and the terminal on the same neutral canvas.
/// Resolve the layers once so overlapping views don't accumulate opacity.
pub(super) fn apply(theme: &mut Theme) {
    let dark = theme.is_dark();
    let pair = |light, night| Hsla::from(rgb(if dark { night } else { light }));
    let canvas = pair(0xf3f3f3, 0x202020);
    let text = pair(0x1b1c22, 0xf1f2f6);
    let muted = pair(0x585d6a, 0xa9adbb);
    let accent = pair(0x0067c0, 0x4cc2ff);
    let on_accent = pair(0xfafcff, 0x00213b);
    let header = pair(0xececef, 0x292a2d);
    let control = pair(0xf9f9fa, 0x303135);
    let hover = canvas.blend(text.opacity(0.055));
    let pressed = canvas.blend(text.opacity(0.10));
    let selected = canvas.blend(accent.opacity(0.14));
    let edge = canvas.blend(text.opacity(0.12));
    let c = &mut theme.colors;

    c.background = canvas;
    c.foreground = text;
    c.muted = header;
    c.muted_foreground = muted;
    c.border = edge;
    c.input = canvas.blend(text.opacity(0.23));
    c.caret = text;
    c.popover = pair(0xf8f8fa, 0x282930);
    c.popover_foreground = text;
    c.overlay = pair(0x10141d, 0x090b10).opacity(if dark { 0.48 } else { 0.25 });
    c.group_box = control;
    c.group_box_foreground = text;
    c.sidebar = pair(0xe6e8ed, 0x2d2e32);
    c.sidebar_foreground = text;
    c.sidebar_border = edge;
    c.sidebar_accent = selected;
    c.sidebar_accent_foreground = text;

    c.list = canvas;
    c.list_head = header;
    c.list_hover = hover;
    c.list_active = selected;
    c.list_active_border = accent;
    c.selection = accent.opacity(0.25);
    c.link = accent;
    c.ring = accent;
    c.progress_bar = accent;
    c.scrollbar = Hsla::transparent_black();
    c.scrollbar_thumb = text.opacity(0.25);
    c.scrollbar_thumb_hover = text.opacity(0.42);

    c.accent = hover;
    c.accent_foreground = text;
    c.primary = accent;
    c.primary_foreground = on_accent;
    c.primary_hover = pair(0x005fad, 0x72ceff);
    c.primary_active = pair(0x005497, 0x37b3f1);
    c.secondary = control;
    c.secondary_foreground = text;
    c.secondary_hover = hover;
    c.secondary_active = pressed;
    c.button = control;
    c.button_foreground = text;
    c.button_hover = hover;
    c.button_active = pressed;
    c.button_primary = accent;
    c.button_primary_foreground = on_accent;
    c.button_primary_hover = c.primary_hover;
    c.button_primary_active = c.primary_active;
    c.button_secondary = control;
    c.button_secondary_foreground = text;
    c.button_secondary_hover = hover;
    c.button_secondary_active = pressed;
    c.switch = pair(0x787e8c, 0x858b99);
    c.switch_thumb = canvas;

    // Status text also appears in the terminal, directly over the canvas.
    c.success = pair(0x006d48, 0x64d69e);
    c.warning = pair(0x885900, 0xf4b446);
    c.danger = pair(0xbe3025, 0xff786c);
    c.button_danger = pair(0xb72d23, 0xb8382e);
    c.button_danger_hover = pair(0xa3261d, 0xc13e34);
    c.button_danger_active = pair(0x89231b, 0xa13027);
    c.button_danger_foreground = rgb(0xfffaf9).into();
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::ThemeMode;

    fn luminance(color: Hsla) -> f32 {
        let c = color.to_rgb();
        let linear = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }

    fn readable(fg: Hsla, bg: Hsla) {
        let (a, b) = (luminance(bg.blend(fg)), luminance(bg));
        let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(
            contrast >= 4.5,
            "{fg:?} over {bg:?} has contrast {contrast}"
        );
    }

    #[test]
    fn both_modes_keep_file_details_and_controls_readable() {
        let mut theme = Theme::default();
        for (mode, expected) in [(ThemeMode::Light, 0xf3f3f3), (ThemeMode::Dark, 0x202020)] {
            theme.mode = mode;
            apply(&mut theme);
            let c = &theme.colors;
            assert_eq!(c.background, Hsla::from(rgb(expected)));
            for bg in [
                c.background,
                c.list_active,
                c.list_hover,
                c.list_head,
                c.popover,
                c.sidebar,
            ] {
                readable(c.foreground, bg);
                readable(c.muted_foreground, bg);
            }
            for fg in [c.success, c.warning, c.danger, c.link] {
                readable(fg, c.background);
            }
            for bg in [
                c.button_primary,
                c.button_primary_hover,
                c.button_primary_active,
            ] {
                readable(c.button_primary_foreground, bg);
            }
            for bg in [
                c.button_danger,
                c.button_danger_hover,
                c.button_danger_active,
            ] {
                readable(c.button_danger_foreground, bg);
            }
        }
    }
}
