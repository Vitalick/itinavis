//! A divider equalizes the two touching spans, preserving other split positions.
use super::{Layout, PaneId, SplitAxis};
use std::collections::BTreeMap;

type Ratios = BTreeMap<PaneId, f32>;

pub(super) fn adjacent(layout: &Layout, key: PaneId, ratios: &mut Ratios) -> bool {
    let Layout::Split { axis, children } = layout else {
        return false;
    };
    if children[1].first() != key {
        return children.iter().any(|child| adjacent(child, key, ratios));
    }
    let mut spans = Vec::new();
    let mut dividers = Vec::new();
    flatten(layout, *axis, 1., ratios, &mut spans, &mut dividers);
    let at = dividers.iter().position(|k| *k == key).unwrap();
    let half = (spans[at] + spans[at + 1]) / 2.;
    spans[at] = half;
    spans[at + 1] = half;
    assign(layout, *axis, &mut spans.into_iter(), ratios);
    true
}

fn flatten(
    layout: &Layout,
    axis: SplitAxis,
    span: f32,
    ratios: &Ratios,
    spans: &mut Vec<f32>,
    keys: &mut Vec<PaneId>,
) {
    if let Layout::Split { axis: a, children } = layout
        && *a == axis
    {
        let key = children[1].first();
        let ratio = ratios.get(&key).copied().unwrap_or(0.5);
        flatten(&children[0], axis, span * ratio, ratios, spans, keys);
        keys.push(key);
        flatten(&children[1], axis, span * (1. - ratio), ratios, spans, keys);
    } else {
        spans.push(span);
    }
}

fn assign(
    layout: &Layout,
    axis: SplitAxis,
    spans: &mut impl Iterator<Item = f32>,
    ratios: &mut Ratios,
) -> f32 {
    if let Layout::Split { axis: a, children } = layout
        && *a == axis
    {
        let left = assign(&children[0], axis, spans, ratios);
        let right = assign(&children[1], axis, spans, ratios);
        ratios.insert(
            children[1].first(),
            (left / (left + right)).clamp(0.05, 0.95),
        );
        left + right
    } else {
        spans.next().unwrap()
    }
}

#[test]
fn horizontal_and_vertical_only_move_the_requested_divider() {
    for axis in [SplitAxis::Rows, SplitAxis::Columns] {
        let layout = Layout::Split {
            axis,
            children: Box::new([
                Layout::Pane(0),
                Layout::Split {
                    axis,
                    children: Box::new([Layout::Pane(1), Layout::Pane(2)]),
                },
            ]),
        };
        let mut ratios = Ratios::from([(1, 0.6), (2, 0.25)]);
        assert!(adjacent(&layout, 1, &mut ratios));
        let mut spans = vec![];
        flatten(&layout, axis, 1., &ratios, &mut spans, &mut vec![]);
        for (span, expected) in spans.iter().zip([0.35, 0.35, 0.30]) {
            assert!((*span - expected).abs() < 0.0001);
        }
        assert!(adjacent(&layout, 2, &mut ratios));
        assert_eq!(ratios[&2], 0.5);
        assert!((ratios[&1] - 0.35).abs() < 0.0001);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Arc, LocalFiles, Location, SplitAxis, Workspace};
    use gpui_kit::{
        AppContext, MouseButton, MouseDownEvent, PlatformInput, TestAppContext, point, px, size,
        test::TestWindowExt,
    };

    #[gpui_kit::test]
    async fn centering_two_rows_keeps_the_third_row_in_place(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
                })
            })
            .await
            .unwrap();
        cx.simulate_window_resize(window, size(px(1160.), px(1050.)));
        cx.update_window(window, |_, win, cx| {
            win.activate_window();
            workspace.update(cx, |w, cx| {
                w.split(SplitAxis::Rows, win, cx);
                w.split(SplitAxis::Rows, win, cx);
                // The first split uses flex sizing, the second is pinned.
                w.ratios.insert(2, 0.35);
                w.layout_epoch += 1;
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let (middle, bottom) = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let split = win.find(("workspace-split", 1usize)).bounds();
                let bottom = win.find(("split-second", 2usize)).bounds().top();
                let pos = point(
                    split.center().x,
                    win.find(("split-second", 1usize)).bounds().top(),
                );
                win.simulate_mouse_move(pos, cx);
                win.render_frame(cx);
                win.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        position: pos,
                        button: MouseButton::Left,
                        click_count: 2,
                        ..Default::default()
                    }),
                    cx,
                );
                ((split.top() + bottom) * 0.5, bottom)
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            for (key, expected) in [(1usize, middle), (2, bottom)] {
                let actual = win.find(("split-second", key)).bounds().top();
                assert!(
                    (actual - expected).abs() <= px(1.),
                    "{actual:?} vs {expected:?}"
                );
            }
        })
        .unwrap();
    }
}
