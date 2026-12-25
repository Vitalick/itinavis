//! Project the saved split tree onto one unit square. Dragging edits shared
//! edges, then a complete tiling is converted back to the existing file format.
use super::{BTreeMap, Layout, PaneId, SplitAxis};

pub(super) type Ratios = BTreeMap<PaneId, f32>;
const EPS: f32 = 0.00001;

fn dimension(axis: SplitAxis) -> usize {
    usize::from(axis == SplitAxis::Rows)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Span {
    pub start: f32,
    pub end: f32,
}
const FULL: Span = Span { start: 0., end: 1. };

impl Span {
    fn overlaps(self, other: Self, touching: bool) -> bool {
        let common = self.end.min(other.end) - self.start.max(other.start);
        if touching {
            common >= -EPS
        } else {
            common > EPS
        }
    }
}

#[derive(Clone, Copy)]
struct Tile {
    id: PaneId,
    span: [Span; 2],
}

#[derive(Clone, Copy)]
pub(super) struct Divider {
    pub axis: SplitAxis,
    pub at: f32,
    pub span: Span,
}

impl Divider {
    fn borders(self, tile: &Tile) -> bool {
        let span = tile.span[dimension(self.axis)];
        (self.at - span.start).abs() < EPS || (self.at - span.end).abs() < EPS
    }
}

#[derive(Default)]
pub(super) struct Grid {
    tiles: Vec<Tile>,
    cuts: Vec<(PaneId, Divider)>,
}

impl Grid {
    pub fn new(layout: &Layout, ratios: &Ratios) -> Self {
        let mut grid = Self::default();
        grid.collect(layout, ratios, [FULL; 2]);
        grid
    }

    // Visiting the split tree directly gives column-major order when each
    // column is split into rows. Use the same geometry as the dividers.
    pub(super) fn pane_order(&self) -> Vec<PaneId> {
        let mut tiles: Vec<_> = self.tiles.iter().collect();
        tiles.sort_by(|a, b| a.span[1].start.total_cmp(&b.span[1].start));
        // A shared edge can be reached through different nested ratios.
        for row in tiles.chunk_by_mut(|a, b| (a.span[1].start - b.span[1].start).abs() <= EPS) {
            row.sort_by(|a, b| a.span[0].start.total_cmp(&b.span[0].start));
        }
        tiles.into_iter().map(|t| t.id).collect()
    }

    fn collect(&mut self, layout: &Layout, ratios: &Ratios, span: [Span; 2]) {
        match layout {
            Layout::Pane(id) => self.tiles.push(Tile { id: *id, span }),
            Layout::Split { axis, children } => {
                let key = children[1].first();
                let d = dimension(*axis);
                let ratio = ratios.get(&key).copied().unwrap_or(0.5);
                let at = span[d].start + (span[d].end - span[d].start) * ratio;
                self.cuts.push((
                    key,
                    Divider {
                        axis: *axis,
                        at,
                        span: span[1 - d],
                    },
                ));
                let (mut a, mut b) = (span, span);
                a[d].end = at;
                b[d].start = at;
                self.collect(&children[0], ratios, a);
                self.collect(&children[1], ratios, b);
            }
        }
    }

    // At a T junction the longer edge cannot bend. Expand to the smallest
    // independently movable segment. A normal drag also crosses four-way joins.
    pub fn divider(&self, key: PaneId, segment_at: Option<f32>) -> Option<Divider> {
        let mut line = self.cuts.iter().find(|(k, _)| *k == key)?.1;
        let cross = 1 - dimension(line.axis);
        if let Some(across) = segment_at {
            line.span = self
                .tiles
                .iter()
                .filter(|t| line.borders(t))
                .map(|t| t.span[cross])
                .find(|s| across >= s.start && across < s.end)?;
        }
        loop {
            let previous = line.span;
            for tile in &self.tiles {
                let span = tile.span[cross];
                if line.borders(tile) && line.span.overlaps(span, segment_at.is_none()) {
                    line.span.start = line.span.start.min(span.start);
                    line.span.end = line.span.end.max(span.end);
                }
            }
            if previous == line.span {
                return Some(line);
            }
        }
    }

    pub fn resize(
        &self,
        line: Divider,
        delta: f32,
        minimum: f32,
        snap: f32,
    ) -> Option<(Layout, Ratios, f32)> {
        let d = dimension(line.axis);
        let affected = |t: &Tile| line.borders(t) && line.span.overlaps(t.span[1 - d], false);
        let (mut low, mut high) = (0_f32, 1_f32);
        for tile in self.tiles.iter().filter(|t| affected(t)) {
            let s = tile.span[d];
            if (s.end - line.at).abs() < EPS {
                low = low.max((s.start + minimum).min(line.at));
            } else {
                high = high.min((s.end - minimum).max(line.at));
            }
        }
        let mut at = (line.at + delta).clamp(low, high);
        // A continuous divider may be the root of the saved tree. Its stationary
        // half is still a snap target even though it has no separate split key.
        let mut nearest = snap;
        for tile in &self.tiles {
            let span = tile.span[1 - d];
            if (span.end - line.span.start).abs() < EPS || (span.start - line.span.end).abs() < EPS
            {
                let candidate = tile.span[d].start;
                let distance = (candidate - (line.at + delta)).abs();
                if distance < nearest && (low..=high).contains(&candidate) {
                    nearest = distance;
                    at = candidate;
                }
            }
        }
        let mut tiles = self.tiles.clone();
        for tile in tiles.iter_mut().filter(|t| affected(t)) {
            let s = &mut tile.span[d];
            if (s.end - line.at).abs() < EPS {
                s.end = at;
            } else {
                s.start = at;
            }
        }
        let mut ratios = Ratios::new();
        let layout = self.partition(&tiles, [FULL; 2], &mut ratios)?;
        Some((layout, ratios, at))
    }

    // Prefer the original split order. Separating one half of a through-line
    // can require changing from columns of rows to rows of columns (or vice
    // versa). Accept only full cuts and leaves covering their entire region.
    fn partition(&self, tiles: &[Tile], area: [Span; 2], ratios: &mut Ratios) -> Option<Layout> {
        if let [tile] = tiles {
            return (tile.span == area).then_some(Layout::Pane(tile.id));
        }
        let original = self.cuts.iter().filter_map(|(id, cut)| {
            let tile = tiles.iter().find(|t| t.id == *id)?;
            Some((cut.axis, tile.span[dimension(cut.axis)].start))
        });
        let alternatives = tiles.iter().flat_map(|t| {
            [
                (SplitAxis::Columns, t.span[0].start),
                (SplitAxis::Rows, t.span[1].start),
            ]
        });
        let (axis, at) = original.chain(alternatives).find(|&(axis, at)| {
            let d = dimension(axis);
            at > area[d].start
                && at < area[d].end
                && tiles
                    .iter()
                    .all(|t| t.span[d].end <= at || t.span[d].start >= at)
        })?;
        let d = dimension(axis);
        let ratio = (at - area[d].start) / (area[d].end - area[d].start);
        if !(0.01..=0.99).contains(&ratio) {
            return None;
        }
        let (a, b): (Vec<_>, Vec<_>) = tiles.iter().copied().partition(|t| t.span[d].end <= at);
        let (mut first, mut second) = (area, area);
        first[d].end = at;
        second[d].start = at;
        let left = self.partition(&a, first, ratios)?;
        let right = self.partition(&b, second, ratios)?;
        ratios.insert(right.first(), ratio);
        Some(Layout::Split {
            axis,
            children: Box::new([left, right]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SplitAxis::{Columns, Rows};

    #[test]
    fn pane_numbers_follow_rows_after_resizing_docking_and_closing() {
        let mut layout = Layout::Pane(8);
        layout.split(8, 3, Columns);
        layout.split(8, 5, Rows);
        layout.split(3, 1, Rows);
        let order = |layout: &Layout| Grid::new(layout, &Ratios::new()).pane_order();
        assert_eq!(order(&layout), [8, 3, 5, 1]);
        let ratios = Ratios::from([(1, 0.4)]);
        assert_eq!(Grid::new(&layout, &ratios).pane_order(), [8, 3, 1, 5]);
        assert!(layout.dock(3, 5, None));
        assert_eq!(order(&layout), [8, 5, 3, 1]);
        assert!(layout.close(8));
        assert_eq!(order(&layout), [3, 5, 1]);
        assert!(layout.dock(1, 3, Some((Rows, true))));
        assert_eq!(order(&layout), [1, 5, 3]);
    }

    #[test]
    fn reject_a_gap_or_overlap_instead_of_committing_a_partial_grid() {
        let mut layout = Layout::Pane(0);
        layout.split(0, 1, Columns);
        let mut grid = Grid::new(&layout, &Ratios::new());
        for edge in [0.4, 0.6] {
            grid.tiles[1].span[0].start = edge;
            assert!(
                grid.partition(&grid.tiles, [FULL; 2], &mut Ratios::new())
                    .is_none()
            );
        }
    }

    #[test]
    fn t_junction_moves_as_one_without_crossing_the_next_divider() {
        let mut layout = Layout::Pane(0);
        layout.split(0, 1, Columns);
        layout.split(1, 2, Rows);
        layout.split(2, 3, Columns);
        let grid = Grid::new(&layout, &Ratios::new());
        let line = grid.divider(1, Some(0.8)).unwrap();
        assert_eq!(line.span, FULL);
        let (moved, ratios, at) = grid.resize(line, 0.7, 0.1, 0.01).unwrap();
        assert_eq!(at, 0.65);
        let grid = Grid::new(&moved, &ratios);
        assert_eq!(grid.tiles.len(), 4);
        assert!((grid.tiles[3].span[0].start - 0.75).abs() < EPS);
    }
}
