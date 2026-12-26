//! A preview owns a temporary split tree. The workspace keeps its live groups,
//! file selections and divider positions, including while a snapshot is saved.
use super::{Layout, PaneId, SplitAxis, Workspace, grid::Ratios};

pub(crate) struct PreviewLayout {
    pub(crate) layout: Layout,
    pub(crate) ratios: Ratios,
    axis: SplitAxis,
    isolated: bool,
}

impl PreviewLayout {
    fn new(
        layout: &Layout,
        ratios: &Ratios,
        source: PaneId,
        target: PaneId,
        axis: SplitAxis,
        isolated: bool,
    ) -> Self {
        let single = Layout::Pane(source);
        let layout = if isolated { &single } else { layout };
        // Follow the source through perpendicular splits to find the divider
        // directly beside it. Project the same side in each parallel row.
        let mut branch = layout;
        let mut boundary = None;
        while let Layout::Split {
            axis: split,
            children,
        } = branch
        {
            let side = usize::from(!children[0].panes().contains(&source));
            if *split == axis {
                boundary = Some((
                    side,
                    ratios.get(&children[1].first()).copied().unwrap_or(0.5),
                ));
                break;
            }
            branch = &children[side];
        }
        let (side, ratio) = boundary.unwrap_or((0, 0.5));
        let mut projected = Ratios::new();
        let kept = if boundary.is_some() {
            source_side(layout, ratios, axis, side, &mut projected)
        } else {
            projected.clone_from(ratios);
            layout.clone()
        };
        let mut children = [kept, Layout::Pane(target)];
        if side == 1 {
            children.swap(0, 1);
        }
        projected.insert(children[1].first(), ratio);
        Self {
            layout: Layout::Split {
                axis,
                children: Box::new(children),
            },
            ratios: projected,
            axis,
            isolated,
        }
    }
}

fn source_side(
    layout: &Layout,
    ratios: &Ratios,
    axis: SplitAxis,
    side: usize,
    projected: &mut Ratios,
) -> Layout {
    let Layout::Split {
        axis: split,
        children,
    } = layout
    else {
        return layout.clone();
    };
    if *split == axis {
        // Preserve nested splits on the retained side.
        let kept = &children[side];
        for id in kept.panes().into_iter().skip(1) {
            if let Some(&ratio) = ratios.get(&id) {
                projected.insert(id, ratio);
            }
        }
        return kept.clone();
    }
    let [a, b] = children
        .each_ref()
        .map(|child| source_side(child, ratios, axis, side, projected));
    if let Some(&ratio) = ratios.get(&children[1].first()) {
        projected.insert(b.first(), ratio);
    }
    Layout::Split {
        axis: *split,
        children: Box::new([a, b]),
    }
}

impl Workspace {
    pub(crate) fn update_preview_layout(&mut self, axis: SplitAxis, isolated: bool) {
        let Some(view) = &self.preview else { return };
        if view
            .projection
            .as_ref()
            .is_some_and(|p| p.axis == axis && p.isolated == isolated)
        {
            return;
        }
        let projection = PreviewLayout::new(
            &self.layout,
            &self.ratios,
            self.group(view.source),
            view.target,
            axis,
            isolated,
        );
        self.divider = None;
        self.preview.as_mut().unwrap().projection = Some(projection);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SplitAxis::{Columns, Rows};
    #[test]
    fn offset_dividers_align_only_in_the_preview() {
        for (axis, across) in [(Columns, Rows), (Rows, Columns)] {
            let mut layout = Layout::Pane(0);
            layout.split(0, 2, across);
            layout.split(0, 1, axis);
            layout.split(2, 3, axis);
            let ratios = Ratios::from([(1, 0.58), (2, 0.45), (3, 0.38)]);
            for (source, panes, key, at) in [(1, [4, 1, 3], 1, 0.58), (2, [0, 2, 4], 4, 0.38)] {
                let p = PreviewLayout::new(&layout, &ratios, source, 4, axis, false);
                assert_eq!(p.layout.panes(), panes);
                assert_eq!(p.ratios[&key], at);
                assert_eq!(p.ratios[&panes[1 + usize::from(source == 1)]], 0.45);
            }
            assert_eq!(layout.panes(), [0, 1, 2, 3]);
            assert_eq!(ratios[&3], 0.38);
            let p = PreviewLayout::new(&layout, &ratios, 3, 4, axis, true);
            assert_eq!(p.layout.panes(), [3, 4]);
            assert_eq!(p.ratios[&4], 0.5);
        }
    }
}
