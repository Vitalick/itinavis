//! Shared surface for resting buttons, joined groups and form fields.
use gpui::{App, BoxShadow, Hsla, Styled, point, px};
use gpui_kit::component::ActiveTheme;

pub(crate) fn fill(cx: &App) -> Hsla {
    cx.theme().button.opacity(0.86)
}

pub(crate) fn edge(cx: &App) -> Hsla {
    cx.theme().border.opacity(0.58)
}

pub(crate) fn raised<T: Styled>(control: T) -> T {
    control.shadow(vec![BoxShadow {
        inset: false,
        color: Hsla::black().opacity(0.09),
        offset: point(px(0.), px(1.)),
        blur_radius: px(3.),
        spread_radius: px(0.),
    }])
}

/// Kit draws the focus ring on top and retains its own caret and selection.
pub fn field_style<T: Styled>(field: T, cx: &App) -> T {
    raised(field)
        .rounded(cx.theme().radius)
        .bg(fill(cx))
        .border_color(edge(cx))
}
