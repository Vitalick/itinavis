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
    pub(crate) fn reflow(&mut self, size: Size, positions: &mut [Option<(u16, u16)>]) {
        if size.cols < 2 {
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
        rows.extend(self.rows.drain(..));
        if size.cols != self.size.cols {
            rows = wrap_lines(rows, size.cols, &mut anchors);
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
        let live_top = rows.len().saturating_sub(height).min(cursor.row);
        let first = live_top.saturating_sub(self.scrollback_len);
        let visible_top = if self.scrollback_offset == 0 {
            live_top
        } else {
            viewport.row.clamp(first, live_top)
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

fn wrap_lines(rows: VecDeque<Row>, cols: u16, anchors: &mut [Anchor]) -> VecDeque<Row> {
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

        // Keep real spaces and styled blanks, discard only unused padding.
        let len = if line.cells.len() <= width {
            line.cells.len()
        } else {
            line.cells
                .iter()
                .rposition(|c| *c != Cell::new())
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
