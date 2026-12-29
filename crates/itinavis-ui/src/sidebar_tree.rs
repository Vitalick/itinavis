//! Shared toolbar controls for the server and saved command sidebars.
use crate::assets::IconName;
use gpui_kit::{
    App, Bounds, Div, ParentElement, Pixels, Styled,
    component::{ActiveTheme, Sizable},
    div,
};

use gpui_kit::component::button::ButtonVariants;
use gpui_kit::{
    InteractiveElement, Role, StatefulInteractiveElement, TestSupportExt, transparent_black,
};
use itinavis::label;
use itinavis_ui_components::{Button, ButtonGroup};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TreeOrder {
    #[default]
    Alphabetic,
    Logical,
    Manual,
}

impl TreeOrder {
    pub(crate) fn button(self, id: &'static str, caption: &'static str, narrow: bool) -> Button {
        let button = Button::new(id)
            .xsmall()
            .ghost()
            .dropdown_caret(!narrow)
            .tooltip(format!("{} · {}", label(id), label(caption)))
            .accessibility_label(label(id));
        if narrow {
            button.icon(if self == Self::Alphabetic {
                IconName::ArrowDownAZ
            } else {
                IconName::ListOrdered
            })
        } else {
            button.label(label(caption))
        }
    }

    pub(crate) fn compare(self, a: &str, b: &str) -> Ordering {
        match self {
            Self::Alphabetic => a.to_lowercase().cmp(&b.to_lowercase()),
            Self::Logical => {
                logical_compare(a.to_lowercase().as_bytes(), b.to_lowercase().as_bytes())
            }
            Self::Manual => Ordering::Equal,
        }
    }
}

// Compare digit runs without parsing integers, including very long numbers.
fn logical_compare(mut a: &[u8], mut b: &[u8]) -> Ordering {
    fn number(bytes: &[u8]) -> (&[u8], &[u8]) {
        let digits = bytes.iter().take_while(|d| d.is_ascii_digit()).count();
        let (digits, rest) = bytes.split_at(digits);
        let leading = digits.iter().take_while(|&&d| d == b'0').count();
        (&digits[leading..], rest)
    }
    while let (Some(x), Some(y)) = (a.first(), b.first()) {
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let (left, tail_a) = number(a);
            let (right, tail_b) = number(b);
            (a, b) = (tail_a, tail_b);
            left.len().cmp(&right.len()).then_with(|| left.cmp(right))
        } else {
            (a, b) = (&a[1..], &b[1..]);
            x.cmp(y)
        };
        if !order.is_eq() {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DropPosition {
    Before,
    Inside,
    After,
}

impl DropPosition {
    pub(crate) fn at(bounds: Bounds<Pixels>, y: Pixels, folder: bool) -> Self {
        let offset = y - bounds.top();
        let edge = bounds.size.height * if folder { 0.25 } else { 0.5 };
        if offset < edge {
            Self::Before
        } else if offset >= bounds.size.height - edge {
            Self::After
        } else {
            Self::Inside
        }
    }

    pub(crate) fn indicator(self, cx: &App) -> Div {
        let indicator = div().absolute().left_0().right_0();
        match self {
            Self::Inside => indicator
                .top_0()
                .bottom_0()
                .rounded_sm()
                .border_2()
                .border_color(cx.theme().link),
            Self::Before => indicator.top_0().h_0p5().bg(cx.theme().link),
            Self::After => indicator.bottom_0().h_0p5().bg(cx.theme().link),
        }
    }
}

#[test]
fn logical_order_compares_runs_of_any_length_and_ignores_case() {
    use TreeOrder::*;
    assert!(Logical.compare("Узел 2.9", "узел 2.10").is_lt());
    assert!(Logical.compare("n99", "n1000000000000000000000000").is_lt());
    assert!(Logical.compare("n02a", "N2b").is_lt());
    assert!(Alphabetic.compare("Узел 2", "узел 10").is_gt());
    assert!(Manual.compare("A", "B").is_eq());
}

#[test]
fn only_folders_accept_a_drop_inside_the_row() {
    use gpui_kit::{px, size};
    let bounds = Bounds::new(Default::default(), size(px(120.), px(20.)));
    assert_eq!(DropPosition::at(bounds, px(3.), true), DropPosition::Before);
    assert_eq!(DropPosition::at(bounds, px(7.), true), DropPosition::Inside);
    assert_eq!(
        DropPosition::at(bounds, px(7.), false),
        DropPosition::Before
    );
    assert_eq!(DropPosition::at(bounds, px(18.), true), DropPosition::After);
}

pub(crate) fn action(id: &'static str, icon: IconName, key: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .xsmall()
        .icon(icon)
        .tooltip(label(key))
        .accessibility_label(label(key))
}

pub(crate) fn list_actions(cx: &App) -> Div {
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
    // Showing checkboxes on the first mark must not move rows under the pointer.
    div()
        .flex()
        .flex_shrink_0()
        .min_h_6()
        .items_center()
        .flex_wrap()
        .gap_0p5()
        .pl_1()
        .border_l_1()
        .border_color(transparent_black())
}

// Keep the full set of item actions together. In a narrow panel the group
// wraps below Select all as a unit, never leaving Delete on a line of its own.
pub(crate) fn item_actions() -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .flex_grow(1.)
        .items_center()
        .justify_end()
        .gap_0p5()
}

pub(crate) fn selection_controls() -> Div {
    div()
        .flex()
        .min_w(gpui_kit::px(72.))
        .min_h_6()
        .flex_shrink_0()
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
    crate::selection_tree::bulk_actions(
        ButtonGroup::new(id).xsmall().compact(),
        select,
        clear,
        !narrow,
    )
}
