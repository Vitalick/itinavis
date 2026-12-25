//! Shared controls and tree guides for the server and saved command sidebars.
use crate::assets::IconName;
use gpui_kit::{
    App, Div, ParentElement, Styled,
    component::{ActiveTheme, Icon, Sizable},
    div, relative, rems,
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

const STEP: f32 = 1.15;

pub(crate) struct Branch(Vec<bool>);

/// For each ancestor column remember whether another sibling follows.
/// Hidden descendants never participate in the calculation.
pub(crate) fn branches(depths: impl DoubleEndedIterator<Item = usize>) -> Vec<Branch> {
    let mut through = Vec::new();
    let mut result = Vec::new();
    for depth in depths.rev() {
        through.resize(depth, false);
        result.push(Branch(through.clone()));
        if let Some(last) = through.last_mut() {
            *last = true;
        }
    }
    result.reverse();
    result
}

impl Branch {
    pub(crate) fn indent(&self) -> gpui_kit::Rems {
        rems(self.0.len() as f32 * STEP)
    }

    pub(crate) fn guides(&self, cx: &App) -> Div {
        let color = cx.theme().muted_foreground.opacity(0.52);
        let mut guides = div()
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(self.indent());
        for (i, &through) in self.0.iter().enumerate() {
            let elbow = i + 1 == self.0.len();
            let x = rems(STEP * (i as f32 + 0.5));
            if through || elbow {
                guides = guides.child(
                    div()
                        .absolute()
                        .left(x)
                        .top_0()
                        .w_px()
                        .bg(color)
                        .h(relative(if through { 1.0 } else { 0.5 })),
                );
            }
            if elbow {
                guides = guides.child(
                    div()
                        .absolute()
                        .left(x)
                        .top(relative(0.5))
                        .w(rems(STEP * 0.48))
                        .h_px()
                        .bg(color),
                );
            }
        }
        guides
    }
}

pub(crate) fn folder(expanded: bool, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .child(
            Icon::new(if expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .small()
            .w(rems(STEP)),
        )
        .child(
            Icon::new(IconName::Folder)
                .small()
                .text_color(cx.theme().link),
        )
}

pub(crate) fn leaf(command: bool, cx: &App) -> Div {
    div()
        .w(rems(STEP))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            Icon::new(if command {
                IconName::SquarePlay
            } else {
                IconName::MonitorDot
            })
            .small()
            .text_color(cx.theme().muted_foreground),
        )
}

#[test]
fn guides_end_at_the_last_visible_sibling_in_each_branch() {
    let layout = |depths: &[usize]| {
        branches(depths.iter().copied())
            .into_iter()
            .map(|b| b.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        layout(&[0, 1, 2, 2, 1, 2, 0]),
        [
            vec![],
            vec![true],
            vec![true, true],
            vec![true, false],
            vec![false],
            vec![false, false],
            vec![]
        ]
    );
    assert_eq!(
        layout(&[0, 1, 1, 2]),
        [vec![], vec![true], vec![false], vec![false, false]]
    );
    assert_eq!(
        layout(&[0, 1, 2]),
        [vec![], vec![false], vec![false, false]]
    );
}
