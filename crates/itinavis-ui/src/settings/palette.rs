use gpui_kit::{Hsla, component::Theme, rgb};

/// Slate surfaces step from canvas to chrome to controls. Indigo marks
/// selection, keyboard focus and the keys of available commands.
pub(super) fn apply(theme: &mut Theme) {
    let dark = theme.is_dark();
    let pair = |light, night| Hsla::from(rgb(if dark { night } else { light }));
    let canvas = pair(0xfcfdff, 0x161a28);
    let text = pair(0x1d253d, 0xf1f3fc);
    let muted = pair(0x48556d, 0xbcc6db);
    let accent = pair(0x443fb5, 0xb4beff);
    let on_accent = pair(0xffffff, 0x171b36);
    let rail = pair(0xe6ebf5, 0x1e2435);
    let header = pair(0xeff3fa, 0x252c40);
    let control = pair(0xffffff, 0x30384f);
    let hover = pair(0xe2e8f4, 0x343e59);
    let selected = pair(0xdbe2ff, 0x344371);
    let pressed = pair(0xc6cff7, 0x3c4d7b);
    let edge = pair(0xc7d1e4, 0x444f6b);
    let c = &mut theme.colors;

    c.background = canvas;
    c.foreground = text;
    c.muted = header;
    c.muted_foreground = muted;
    c.border = edge;
    c.input = pair(0x65738d, 0x95a3be);
    c.caret = text;
    c.popover = pair(0xf7f9ff, 0x282f46);
    c.popover_foreground = text;
    c.overlay = pair(0x10141d, 0x090b10).opacity(if dark { 0.48 } else { 0.25 });
    c.group_box = header;
    c.group_box_foreground = text;
    c.title_bar = pair(0x252750, 0x101329);
    c.title_bar_border = pair(0x494b77, 0x39446a);
    c.status_bar = rail;
    c.status_bar_border = edge;
    c.window_border = edge;
    c.sidebar = rail;
    c.sidebar_foreground = text;
    c.sidebar_border = edge;
    c.sidebar_accent = selected;
    c.sidebar_accent_foreground = text;
    c.sidebar_primary = accent;
    c.sidebar_primary_foreground = on_accent;
    c.tab_bar = rail;
    c.tab_bar_segmented = rail;
    c.tab = header;
    c.tab_foreground = muted;
    c.tab_active = canvas;
    c.tab_active_foreground = text;

    c.list = canvas;
    c.list_even = pair(0xf6f8fd, 0x1a2030);
    c.list_head = header;
    c.list_hover = hover;
    c.list_active = selected;
    c.list_active_border = accent;
    c.list_highlight_foreground = accent;
    c.table = canvas;
    c.table_even = c.list_even;
    c.table_head = header;
    c.table_head_foreground = text;
    c.table_foot = rail;
    c.table_foot_foreground = text;
    c.table_row_border = edge;
    c.table_hover = hover;
    c.table_active = selected;
    c.table_active_border = accent;
    c.selection = accent.opacity(0.22);
    c.drag_border = accent;
    c.drop_target = accent.opacity(0.16);
    c.link = accent;
    c.link_hover = pair(0x332ca3, 0xd2d8ff);
    c.link_active = pair(0x292580, 0xecedff);
    c.ring = accent;
    c.progress_bar = accent;
    c.scrollbar = Hsla::transparent_black();
    c.scrollbar_thumb = text.opacity(0.25);
    c.scrollbar_thumb_hover = text.opacity(0.42);

    c.accent = hover;
    c.accent_foreground = text;
    c.primary = accent;
    c.primary_foreground = on_accent;
    c.primary_hover = pair(0x3833a1, 0xcbd2ff);
    c.primary_active = pair(0x302987, 0x98a7ff);
    c.secondary = control;
    c.secondary_foreground = text;
    c.secondary_hover = hover;
    c.secondary_active = pressed;
    c.button = control;
    c.button_foreground = text;
    c.button_hover = selected;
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
    c.success = pair(0x00623f, 0x6ee7b7);
    c.warning = pair(0x825100, 0xffc653);
    c.danger = pair(0xb21e2e, 0xff9a93);
    c.info = accent;
    c.info_foreground = on_accent;
    c.success_foreground = on_accent;
    c.warning_foreground = on_accent;
    c.danger_foreground = on_accent;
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

    fn check_contrast(fg: Hsla, bg: Hsla, minimum: f32) {
        let (a, b) = (luminance(bg.blend(fg)), luminance(bg));
        let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(
            contrast >= minimum,
            "{fg:?} over {bg:?} has contrast {contrast}, need {minimum}"
        );
    }

    fn readable(fg: Hsla, bg: Hsla) {
        check_contrast(fg, bg, 4.5);
    }

    #[test]
    fn both_modes_keep_file_details_and_controls_readable() {
        let mut theme = Theme::default();
        for (mode, expected) in [(ThemeMode::Light, 0xfcfdff), (ThemeMode::Dark, 0x161a28)] {
            theme.mode = mode;
            apply(&mut theme);
            let c = &theme.colors;
            assert_eq!(c.background, Hsla::from(rgb(expected)));
            let (ink, hover, open) = crate::menus::menu_button_colors(&theme);
            assert_ne!(hover, open);
            for bg in [c.title_bar, hover, open] {
                readable(ink, bg);
            }
            assert_ne!(c.button, c.button_hover);
            assert_ne!(c.button_hover, c.button_active);
            for bg in [c.button, c.button_hover, c.button_active] {
                readable(c.button_foreground, bg);
                check_contrast(c.button_primary, bg, 3.);
                check_contrast(c.ring, bg, 3.);
            }
            for bg in [
                c.background,
                c.group_box,
                c.list_even,
                c.list_active,
                c.list_hover,
                c.list_head,
                c.popover,
                c.sidebar,
                c.tab_bar,
                c.table_head,
                c.table_even,
                c.table_hover,
                c.table_active,
            ] {
                readable(c.foreground, bg);
                readable(c.muted_foreground, bg);
                readable(c.link, bg);
                check_contrast(c.ring, bg, 3.);
            }
            readable(c.tab_foreground, c.tab);
            readable(c.tab_active_foreground, c.tab_active);
            readable(c.foreground, c.background.blend(c.selection));
            for bg in [c.background, c.sidebar, c.popover, c.button] {
                check_contrast(c.input, bg, 3.);
                for fg in [
                    c.success,
                    c.warning,
                    c.danger,
                    c.info,
                    c.link_hover,
                    c.link_active,
                ] {
                    readable(fg, bg);
                }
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
