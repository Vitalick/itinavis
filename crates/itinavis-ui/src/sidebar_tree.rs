//! Guides for the visible, depth-first rows of either sidebar tree.
use crate::assets::IconName;
use gpui_kit::{
    App, Div, ParentElement, Styled,
    component::{ActiveTheme, Icon, Sizable},
    div, relative, rems,
};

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
