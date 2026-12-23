//! Resize the primary buffer without replaying escape sequences or changing
//! input modes. Rows on either side of the scrollback boundary can belong
//! to the same logical line.
use super::{Grid, Pos, Size};
use crate::{row::Row, Cell};
use std::collections::VecDeque;

struct Anchor {
    source_row: usize,
    column: usize,
    row: usize,
}

impl Anchor {
    fn new(row: usize, column: u16) -> Self {
        Self {
            source_row: row,
            column: column.into(),
            row,
        }
    }

    fn cursor(&self, top: usize, size: Size) -> Pos {
        Pos {
            row: self.row.saturating_sub(top).min(usize::from(size.rows - 1)) as u16,
            // A cursor just past the last printed cell wraps on the next write.
            col: self.column.min(usize::from(size.cols)) as u16,
        }
    }
}

impl Grid {
    pub(super) fn reset_history_fill(&mut self) {
        if self.scrollback_offset == self.history_fill {
            self.scrollback_offset = 0;
        }
        self.history_fill = 0;
        self.fill_limit = 0;
    }

    // Host repaints may span multiple reads and temporarily move the
    // cursor to the last row. Only cover unused cells below the cursor.
    pub(crate) fn update_history_fill(&mut self) {
        if self.fill_limit == 0 {
            return;
        }
        let below = self.rows.len() - usize::from(self.pos.row) - 1;
        let fill = self
            .rows
            .iter()
            .rev()
            .take(self.fill_limit.min(below))
            .take_while(|r| r.cells.iter().all(|c| *c == Cell::new()))
            .count();
        if self.scrollback_offset == self.history_fill {
            self.scrollback_offset = fill;
        } else {
            self.scrollback_offset = self.scrollback_offset.max(fill);
        }
        self.history_fill = fill;
    }

    pub(crate) fn reflow(&mut self, size: Size, positions: &mut [Option<(u16, u16)>]) {
        if size.cols < 2 {
            self.reset_history_fill();
            self.set_size(size);
            positions.fill(None);
            return;
        }
        let history = self.scrollback.len();
        let top = history - self.scrollback_offset;
        let cursor = |p: Pos| Anchor::new(history + usize::from(p.row), p.col);
        let mut anchors = vec![
            cursor(self.pos),
            cursor(self.saved_pos),
            Anchor::new(top, 0),
            Anchor::new(history, 0),
        ];
        anchors.extend(
            positions
                .iter()
                .flatten()
                .map(|&(r, c)| Anchor::new(top + usize::from(r), c)),
        );

        let mut rows = std::mem::take(&mut self.scrollback);
        self.rows.truncate(self.rows.len() - self.history_fill);
        rows.extend(self.rows.drain(..));
        if size.cols != self.size.cols {
            rows = wrap_lines(rows, size.cols, &mut anchors, self.repaint_on_resize);
        }

        let [cursor, saved, viewport, live, tracked @ ..] = anchors.as_slice() else {
            unreachable!()
        };
        let height = usize::from(size.rows);
        // Use spare rows below the cursor for newly wrapped text before
        // pushing any of the live screen into scrollback.
        while rows.len() > live.row + height
            && rows.len() > cursor.row + 1
            && rows
                .back()
                .is_some_and(|r| r.cells.iter().all(|c| *c == Cell::new()))
        {
            rows.pop_back();
        }
        let bottom = rows.len().saturating_sub(height).min(cursor.row);
        // ConPTY redraws from its old top line. Keep those coordinates
        // intact and show earlier lines from history above the host grid.
        let live_top = if self.repaint_on_resize {
            bottom.max(live.row).min(cursor.row)
        } else {
            bottom
        };
        let first = live_top.saturating_sub(self.scrollback_len);
        let following = bottom.max(first);
        let visible_top = if self.scrollback() == 0 {
            following
        } else {
            viewport.row.clamp(first, following)
        };
        for (position, at) in positions.iter_mut().filter(|p| p.is_some()).zip(tracked) {
            *position = (visible_top..rows.len().min(visible_top + height))
                .contains(&at.row)
                .then(|| {
                    (
                        (at.row - visible_top) as u16,
                        at.column.min(usize::from(size.cols - 1)) as u16,
                    )
                });
        }
        self.pos = cursor.cursor(live_top, size);
        self.saved_pos = saved.cursor(live_top, size);
        self.scrollback_offset = live_top - visible_top;
        self.history_fill = live_top - following;
        self.fill_limit = self.history_fill;
        rows.drain(..first);
        self.rows = rows.drain(live_top - first..).take(height).collect();
        self.scrollback = rows;
        self.rows.resize_with(height, || Row::new(size.cols));

        if self.scroll_bottom == self.size.rows - 1 || self.scroll_bottom >= size.rows {
            self.scroll_bottom = size.rows - 1;
        }
        if self.scroll_top >= self.scroll_bottom {
            self.scroll_top = 0;
        }
        self.size = size;
    }
}

fn wrap_lines(
    rows: VecDeque<Row>,
    cols: u16,
    anchors: &mut [Anchor],
    repaint_on_resize: bool,
) -> VecDeque<Row> {
    let width = usize::from(cols);
    let mut output = VecDeque::with_capacity(rows.len());
    let mut input = rows.into_iter().enumerate();
    while let Some((first, mut line)) = input.next() {
        let mut last = first;
        while line.wrapped() {
            let Some((index, mut next)) = input.next() else {
                break;
            };
            last = index;
            // Do not turn the padding before a wrapped wide glyph into a space.
            if next.cells.first().is_some_and(Cell::is_wide)
                && line.cells.last() == Some(&Cell::new())
            {
                line.cells.pop();
            }
            for at in anchors.iter_mut().filter(|at| at.source_row == index) {
                at.column += line.cells.len();
            }
            line.wrap(next.wrapped());
            line.cells.append(&mut next.cells);
        }

        // ConPTY erases to the right margin with the last glyph's colors.
        // Wrapping this padding would push extra rows into history before
        // the host repaints. Keep real spaces and wide continuations.
        let len = if line.cells.len() <= width {
            line.cells.len()
        } else {
            line.cells
                .iter()
                .rposition(|c| {
                    if repaint_on_resize {
                        c.has_contents() || c.is_wide_continuation()
                    } else {
                        *c != Cell::new()
                    }
                })
                .map_or(0, |i| i + 1)
        };
        let mut start = 0;
        loop {
            let mut end = (start + width).min(len);
            if end < len && line.cells[end - 1].is_wide() {
                end -= 1;
            }
            // Once mapped, column is relative to the output row and hence
            // smaller than the next segment's start.
            for at in anchors
                .iter_mut()
                .filter(|at| (first..=last).contains(&at.source_row))
            {
                if at.column >= start && (at.column < end || end == len) {
                    at.row = output.len();
                    at.column -= start;
                }
            }
            if end == len && start == 0 {
                // Most history entries fit on a single row. Reuse their storage.
                line.resize(cols, Cell::new());
                output.push_back(line);
                break;
            }
            let mut row = Row::new(cols);
            row.cells[..end - start].clone_from_slice(&line.cells[start..end]);
            row.wrap(end < len);
            output.push_back(row);
            if end == len {
                break;
            }
            start = end;
        }
    }
    output
}
