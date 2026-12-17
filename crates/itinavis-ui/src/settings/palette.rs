use gpui_kit::{Hsla, component::Theme, rgb};

/// Separate layers by lightness. Reserve the muted violet for focus,
/// links and small indicators, never the tab strip or the command bar.
pub(super) fn apply(theme: &mut Theme) {
    let dark = theme.is_dark();
    let pair = |light, night| Hsla::from(rgb(if dark { night } else { light }));
    let canvas = pair(0xf8f8f9, 0x1d1e20);
    let text = pair(0x292a2e, 0xe9eaec);
    let muted = pair(0x565960, 0xb8bbc1);
    let accent = pair(0x60628a, 0xadafce);
    let on_accent = pair(0xffffff, 0x1d1e20);
    let rail = pair(0xe4e5e8, 0x252629);
    let header = pair(0xf1f2f4, 0x2f3033);
    let control = pair(0xffffff, 0x393b3f);
    let hover = pair(0xecedef, 0x343539);
    let selected = pair(0xe5e4ed, 0x3d3c47);
    let pressed = pair(0xd5d6e0, 0x53555c);
    let edge = pair(0xc6c8cc, 0x4c4e53);
    let c = &mut theme.colors;

    c.background = canvas;
    c.foreground = text;
    c.muted = header;
    c.muted_foreground = muted;
    c.border = edge;
    c.input = pair(0x73767d, 0x90939a);
    c.caret = text;
    c.popover = pair(0xfafafb, 0x303135);
    c.popover_foreground = text;
    c.overlay = pair(0x10141d, 0x090b10).opacity(if dark { 0.48 } else { 0.25 });
    c.group_box = control.opacity(0.10);
    c.group_box_foreground = text;
    c.title_bar = pair(0xf1f2f4, 0x171719);
    c.title_bar_border = pair(0xc6c8cc, 0x404145);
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
    c.tab_bar = pair(0xd8d9dd, 0x090a0d);
    c.tab_bar_segmented = c.tab_bar;
    c.tab = pair(0xe8e9eb, 0x151618);
    c.tab_foreground = pair(0x45474c, 0xc9cbd0);
    c.tab_active = canvas;
    c.tab_active_foreground = text;

    c.list = canvas;
    c.list_even = pair(0xf9f9fa, 0x212224);
    c.list_head = header;
    c.list_hover = hover;
    c.list_active = selected;
    c.list_active_border = pair(0x7d7e94, 0x9497af);
    c.list_highlight_foreground = pair(0x4f5276, 0xbfc4df);
    c.table = canvas;
    c.table_even = c.list_even;
    c.table_head = header;
    c.table_head_foreground = text;
    c.table_foot = rail;
    c.table_foot_foreground = text;
    c.table_row_border = edge;
    c.table_hover = hover;
    c.table_active = selected;
    c.table_active_border = c.list_active_border;
    c.selection = accent.opacity(0.18);
    c.drag_border = accent;
    c.drop_target = accent.opacity(0.16);
    c.link = c.list_highlight_foreground;
    c.link_hover = pair(0x423e56, 0xd0cbe1);
    c.link_active = pair(0x373348, 0xe2deed);
    c.ring = accent;
    c.progress_bar = accent;
    c.scrollbar = Hsla::transparent_black();
    c.scrollbar_thumb = text.opacity(0.25);
    c.scrollbar_thumb_hover = text.opacity(0.42);

    c.accent = hover;
    c.accent_foreground = text;
    c.primary = accent;
    c.primary_foreground = on_accent;
    c.primary_hover = pair(0x58526f, 0xc5bdd8);
    c.primary_active = pair(0x4c465f, 0xa39aba);
    c.secondary = control;
    c.secondary_foreground = text;
    c.secondary_hover = hover;
    c.secondary_active = pressed;
    c.button = control;
    c.button_foreground = text;
    c.button_hover = pair(0xe9eaf0, 0x45474d);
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
    c.info = c.link;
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
    fn both_modes_keep_surfaces_and_shortcuts_neutral() {
        let mut theme = Theme::default();
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            theme.mode = mode;
            apply(&mut theme);
            let c = &theme.colors;
            assert_eq!(c.tab_active, c.background);
            assert!(luminance(c.tab) < luminance(c.tab_active));
            for surface in [
                c.background,
                c.title_bar,
                c.sidebar,
                c.muted,
                c.tab_bar,
                c.tab,
                c.tab_active,
                c.popover,
                c.button,
                c.button_active,
                c.button_hover,
                c.table_head,
                c.list_active,
            ] {
                let rgb = surface.to_rgb();
                let spread = rgb.r.max(rgb.g).max(rgb.b) - rgb.r.min(rgb.g).min(rgb.b);
                assert!(spread <= 12. / 255., "Tinted surface {surface:?}");
            }
            for (fg, bg) in [
                (c.popover_foreground, c.popover),
                (c.muted_foreground, c.muted),
                (c.foreground, c.button_active),
                (c.tab_foreground, c.tab),
                (c.tab_foreground, c.button),
            ] {
                readable(fg, bg);
            }
            // Inactive controls still need an edge on both sides. A keycap
            // is a surface, not a second high-contrast primary button.
            for bg in [c.tab, c.muted, c.button] {
                check_contrast(c.border, bg, 1.24);
            }
            for (surface, base) in [
                (c.button_active, c.button),
                (c.muted, c.sidebar),
                (c.tab, c.tab_bar),
                (c.tab_active, c.tab),
                (c.button, c.muted),
            ] {
                check_contrast(surface, base, 1.08);
                let a = luminance(surface);
                let b = luminance(base);
                assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) < 1.65);
            }
        }
    }

    #[test]
    fn both_modes_keep_file_details_and_controls_readable() {
        let mut theme = Theme::default();
        for (mode, expected) in [(ThemeMode::Light, 0xf8f8f9), (ThemeMode::Dark, 0x1d1e20)] {
            theme.mode = mode;
            apply(&mut theme);
            let c = &theme.colors;
            assert_eq!(c.background, Hsla::from(rgb(expected)));
            let group = c.background.blend(c.group_box);
            assert_eq!(c.group_box.a, 0.1);
            check_contrast(c.button, group, 1.05);
            readable(c.group_box_foreground, group);
            let (ink, hover, open) = crate::menus::menu_button_colors(&theme);
            // Kit draws the standard window controls with the theme foreground.
            assert_eq!(ink, c.foreground);
            readable(c.warning_foreground, c.warning);
            assert_ne!(hover, open);
            for bg in [c.title_bar, hover, open] {
                readable(ink, bg);
            }
            check_contrast(c.button, c.button_hover, 1.15);
            check_contrast(c.button_hover, c.button_active, 1.15);
            for bg in [c.button, c.button_hover, c.button_active] {
                readable(c.button_foreground, bg);
                check_contrast(c.button_primary, bg, 3.);
                check_contrast(c.ring, bg, 3.);
            }
            for bg in [
                c.background,
                group,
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
            check_contrast(c.list_active_border, c.list_active, 3.);
            check_contrast(c.list_active_border, c.muted, 3.);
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
