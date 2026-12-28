//! Shared list, selection column and branches for servers, commands and recipients.
//! Each caller supplies its checkbox action and the behavior of the row content.
use crate::{assets::IconName, controls::Checkbox};
use gpui_kit::{
    App, Div, FontWeight, IntoElement, ParentElement, Styled,
    component::{ActiveTheme, Icon, Sizable},
    div,
    prelude::FluentBuilder,
    relative, rems,
};
use itinavis::label;
use itinavis_ui_components::{Button, ButtonGroup};

/// Keep labels, icons and accessible names together. Each list provides the
/// callbacks and decides which entries are eligible for selection.
pub(crate) fn bulk_actions(
    group: ButtonGroup,
    select: Button,
    clear: Button,
    show_labels: bool,
) -> ButtonGroup {
    let action = |button: Button, key: &str, icon: IconName| {
        let title = label(key);
        button
            .icon(icon)
            .accessibility_label(title.clone())
            .when(show_labels, |b| b.label(title.clone()))
            .tooltip(title)
    };
    group
        .child(action(select, "common.select_all", IconName::CheckCheck))
        .child(action(clear, "common.clear_all", IconName::Eraser))
}

pub(crate) fn list(cx: &App) -> Div {
    div()
        .min_h_0()
        .p_1()
        .bg(cx.theme().table)
        .rounded_md()
        .border_1()
        .border_color(cx.theme().table_row_border)
}

pub(crate) fn row(selected: bool, checkbox: Option<Checkbox>, cx: &App) -> Div {
    div()
        .flex()
        .w_full()
        .gap_1()
        .items_center()
        .min_w_0()
        .flex_shrink_0()
        .rounded_sm()
        .px_1()
        .when(selected, |d| d.bg(cx.theme().list_active))
        .children(checkbox)
}

pub(crate) enum Item {
    Folder { expanded: bool },
    Server,
    Command,
    Terminal,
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
    pub(crate) fn root() -> Self {
        Self(Vec::new())
    }

    fn indent(&self) -> gpui_kit::Rems {
        rems(self.0.len() as f32 * STEP)
    }

    fn guides(&self, cx: &App) -> Div {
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

    pub(crate) fn item(&self, kind: Item, label: impl IntoElement, cx: &App) -> Div {
        self.item_colored(kind, label, None, cx)
    }

    pub(crate) fn item_colored(
        &self,
        kind: Item,
        label: impl IntoElement,
        color: Option<gpui_kit::Hsla>,
        cx: &App,
    ) -> Div {
        let color = color.unwrap_or(cx.theme().muted_foreground);
        let icon = match kind {
            Item::Folder { expanded } => folder(expanded, cx),
            Item::Server => leaf(IconName::MonitorDot, color),
            Item::Command => leaf(IconName::SquarePlay, color),
            Item::Terminal => leaf(IconName::SquareTerminal, color),
        };
        div()
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .h(rems(1.5))
            .pl(self.indent())
            .child(self.guides(cx))
            .child(icon)
            .when(matches!(kind, Item::Folder { .. }), |d| {
                d.font_weight(FontWeight::SEMIBOLD)
            })
            .child(div().min_w_0().flex_1().pl_1().truncate().child(label))
    }
}

fn folder(expanded: bool, cx: &App) -> Div {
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

fn leaf(icon: IconName, color: gpui_kit::Hsla) -> Div {
    div()
        .w(rems(STEP))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::new(icon).small().text_color(color))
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
