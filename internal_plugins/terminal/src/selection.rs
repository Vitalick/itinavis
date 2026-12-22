use vt100::Screen;

/// Inclusive positions in the visible grid. Either end can start a drag.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Selection {
    start: (u16, u16),
    end: (u16, u16),
    block: bool,
}

impl Selection {
    /// Select from one grid cell to another, optionally as a rectangle.
    pub fn new(a: (u16, u16), b: (u16, u16), block: bool) -> Self {
        Self {
            start: a.min(b),
            end: a.max(b),
            block,
        }
    }

    /// True if both ends are still visible after resizing the terminal.
    pub fn fits(self, rows: u16, cols: u16) -> bool {
        self.end.0 < rows && self.start.1.max(self.end.1) < cols
    }

    /// Select the run of non-blank characters under the pointer.
    pub fn word(screen: &Screen, (row, col): (u16, u16)) -> Self {
        let nonblank = |c| {
            screen.cell(row, c).is_some_and(|cell| {
                cell.is_wide_continuation() || !cell.contents().trim().is_empty()
            })
        };
        let (mut first, mut last) = (col, col);
        if nonblank(col) {
            while first > 0 && nonblank(first - 1) {
                first -= 1;
            }
            while last < screen.size().1.saturating_sub(1) && nonblank(last + 1) {
                last += 1;
            }
        }
        Self::new((row, first), (row, last), false)
    }

    pub(crate) fn contains(self, row: u16, col: u16) -> bool {
        if self.block {
            (self.start.0..=self.end.0).contains(&row)
                && (self.start.1.min(self.end.1)..=self.start.1.max(self.end.1)).contains(&col)
        } else {
            (self.start..=self.end).contains(&(row, col))
        }
    }

    /// Interpret the two ends of a normal selection as opposite corners.
    pub fn as_block(self) -> Self {
        Self {
            block: true,
            ..self
        }
    }

    /// Read full glyphs, joining soft wraps for a normal selection. Rectangles
    /// always preserve physical rows and the width of empty grid cells.
    pub fn text(self, screen: &Screen) -> String {
        self.extract(screen, false)
    }

    /// Preserve soft wraps as line breaks, including in a normal selection.
    pub fn text_with_wraps(self, screen: &Screen) -> String {
        self.extract(screen, true)
    }

    fn extract(self, screen: &Screen, keep_wraps: bool) -> String {
        if self.block {
            return self.block_text(screen);
        }
        let (rows, cols) = screen.size();
        let mut text = String::new();
        for row in self.start.0..=self.end.0.min(rows.saturating_sub(1)) {
            if row > self.start.0 && (keep_wraps || !screen.row_wrapped(row - 1)) {
                text.push('\n');
            }
            let mut end = text.len();
            for col in 0..cols {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation()
                    || !(self.contains(row, col) || cell.is_wide() && self.contains(row, col + 1))
                {
                    continue;
                }
                if cell.has_contents() {
                    text.push_str(cell.contents());
                    end = text.len();
                } else {
                    text.push(' ');
                }
            }
            text.truncate(end);
        }
        text
    }

    fn block_text(self, screen: &Screen) -> String {
        let (height, width) = screen.size();
        let left = self.start.1.min(self.end.1);
        let right = self.start.1.max(self.end.1).min(width.saturating_sub(1));
        if left > right || height == 0 || width == 0 {
            return String::new();
        }
        let rows = self.start.0..=self.end.0.min(height - 1);
        // A wide glyph touching either edge belongs to the selection in full.
        // Align the other rows with padding, never with unselected neighbors.
        let extends_left = |row| {
            left > 0
                && screen
                    .cell(row, left)
                    .is_some_and(|c| c.is_wide_continuation())
        };
        let extends_right = |row| screen.cell(row, right).is_some_and(|c| c.is_wide());
        let extra_left = rows.clone().any(extends_left);
        let extra_right = rows.clone().any(extends_right);
        let mut text = String::new();
        for row in rows {
            if row != self.start.0 {
                text.push('\n');
            }
            let first = if extends_left(row) {
                left - 1
            } else {
                if extra_left {
                    text.push(' ');
                }
                left
            };
            for col in first..=right {
                match screen.cell(row, col) {
                    Some(cell) if cell.is_wide_continuation() => {}
                    Some(cell) if cell.has_contents() => text.push_str(cell.contents()),
                    _ => text.push(' '),
                }
            }
            if extra_right && !extends_right(row) {
                text.push(' ');
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversed_rectangle_and_wide_chars() {
        let mut p = vt100::Parser::new(4, 8, 0);
        p.process("ab界d\r\nefghi".as_bytes());
        let s = p.screen();
        assert_eq!(Selection::new((1, 1), (0, 3), true).text(s), "b界\nfgh");
        assert_eq!(Selection::new((1, 1), (0, 3), false).text(s), "界d\nef");
        assert_eq!(Selection::word(s, (0, 3)).text(s), "ab界d");
    }

    #[test]
    fn soft_wrap_is_joined_except_in_block_mode() {
        let mut p = vt100::Parser::new(3, 4, 0);
        p.process("éa\u{301}cdEF".as_bytes());
        let s = p.screen();
        assert_eq!(
            Selection::new((0, 0), (1, 3), false).text(s),
            "éa\u{301}cdEF"
        );
        assert_eq!(
            Selection::new((0, 0), (1, 3), false).text_with_wraps(s),
            "éa\u{301}cd\nEF"
        );
        assert_eq!(
            Selection::new((0, 0), (1, 3), true).text(s),
            "éa\u{301}cd\nEF  "
        );
    }

    #[test]
    fn rectangular_copy_keeps_blank_rows_and_does_not_copy_adjacent_text() {
        let mut p = vt100::Parser::new(4, 10, 0);
        p.process("xabcdz\r\n\r\nxA\u{301}".as_bytes());
        let s = p.screen();
        let selection = Selection::new((2, 4), (0, 1), false);
        assert_eq!(selection.as_block().text(s), "abcd\n    \nA\u{301}   ");
        assert_eq!(selection.text(s), "abcdz\n\nxA\u{301}");
    }

    #[test]
    fn clipped_wide_glyphs_are_whole_with_columns_aligned() {
        let mut p = vt100::Parser::new(4, 10, 0);
        p.process("界ab界\r\nXcdefY\r\nXcd".as_bytes());
        let s = p.screen();
        for (start, end) in [((0, 1), (2, 4)), ((2, 1), (0, 4))] {
            let selected = Selection::new(start, end, true);
            assert_eq!(selected.text(s), "界ab界\n cdef \n cd   ");
            assert_eq!(selected.text_with_wraps(s), selected.text(s));
        }
    }
}
