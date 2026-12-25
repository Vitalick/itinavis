//! Shared toolbar controls for the server and saved command sidebars.
use crate::assets::IconName;
use gpui_kit::{
    App, Div, ParentElement, Styled,
    component::{ActiveTheme, Sizable},
    div,
};

use gpui_kit::component::button::ButtonVariants;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    InteractiveElement, Role, StatefulInteractiveElement, TestSupportExt, transparent_black,
};
use itinavis::label;
use itinavis_ui_components::{Button, ButtonGroup};

pub(crate) fn action(id: &'static str, icon: IconName, key: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .xsmall()
        .icon(icon)
        .tooltip(label(key))
        .accessibility_label(label(key))
}

pub(crate) fn heading_actions(cx: &App) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().group_box)
}

pub(crate) fn selection_bar() -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_start()
        .gap_0p5()
        .pl_1()
        .border_l_1()
        .border_color(transparent_black())
}

pub(crate) fn selection_controls() -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .flex_wrap()
        .items_center()
        .gap_1()
}

pub(crate) fn selection_summary(id: &'static str, count: String) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .text_xs()
        .gap_1()
        .items_center()
        .child(
            div()
                .id(id)
                .test_support()
                .role(Role::Status)
                .aria_label(count.clone())
                .min_w_0()
                .flex_1()
                .truncate()
                .child(count.clone())
                .tooltip(move |win, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(count.clone()).build(win, cx)
                }),
        )
}

pub(crate) fn selection_actions(
    id: &'static str,
    select: Button,
    clear: Button,
    narrow: bool,
) -> ButtonGroup {
    ButtonGroup::new(id)
        .xsmall()
        .child(
            select
                .when(narrow, |b| b.px_0p5())
                .label(label("server.selection.select_all")),
        )
        .child(
            clear
                .when(narrow, |b| b.px_0p5())
                .label(label(if narrow {
                    "server.selection.clear_short"
                } else {
                    "server.selection.clear_all"
                }))
                .accessibility_label(label("server.selection.clear_all"))
                .tooltip(label("server.selection.clear_selection")),
        )
}
