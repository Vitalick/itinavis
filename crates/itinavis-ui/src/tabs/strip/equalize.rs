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
