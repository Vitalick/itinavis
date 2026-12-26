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

    /// Resize the screen and follow the selected cells through soft wraps.
    /// A selection that no longer fits in the viewport is cleared.
    pub fn resize_screen(
        screen: &mut Screen,
        rows: u16,
        cols: u16,
        selection: Option<Self>,
    ) -> Option<Self> {
        let Some(selection) = selection else {
            screen.set_size(rows, cols);
            return None;
        };
        let mut ends = [Some(selection.start), Some(selection.end)];
        screen.resize_with_positions(rows, cols, &mut ends);
        Some(Self::new(ends[0]?, ends[1]?, selection.block))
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

    /// Whether this grid position belongs to the selection.
    pub fn contains(self, row: u16, col: u16) -> bool {
        if self.block {
            (self.start.0..=self.end.0).contains(&row)
                && (self.start.1.min(self.end.1)..=self.start.1.max(self.end.1)).contains(&col)
        } else {
            (self.start..=self.end).contains(&(row, col))
        }
    }

    pub fn is_block(self) -> bool {
        self.block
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
    fn host_repaint_does_not_duplicate_rows_after_colored_line_erasure() {
        let mut p = vt100::Parser::new(4, 10, 10);
        p.screen_mut().set_resize_repaint(true);
        p.process(b"1\r\n2\r\n3\r\n4\r\n\x1b[31mred\x1b[K\x1b[m\r\n$ ");
        p.screen_mut().set_size(3, 8);
        p.process(b"\x1b[H4\x1b[K\r\n\x1b[31mred\x1b[K\x1b[m\r\n$ ");
        p.screen_mut().set_size(6, 10);
        assert_eq!(p.screen().contents(), "1\n2\n3\n4\nred\n$ ");
        assert_eq!(p.screen().display_cursor_position(), (5, 2));
    }

    #[test]
    fn host_repaint_keeps_history_above_the_live_prompt() {
        let mut p = vt100::Parser::new(3, 10, 10);
        p.screen_mut().set_resize_repaint(true);
        p.process(b"1\r\n2\r\n3\r\n4\r\n5\r\n$ ");
        let selection = Some(Selection::new((1, 0), (1, 0), false));
        let mut selected = Selection::resize_screen(p.screen_mut(), 5, 12, selection);
        // A host repaint can be split between clearing the last row
        // and moving the cursor back to the original prompt.
        p.process(b"\x1b[H4\x1b[K\r\n5\x1b[K\r\n$ \x1b[K\r\n\x1b[K\r\n\x1b[K");
        p.process(b"\x1b[3;3H");
        assert_eq!(p.screen().cursor_position(), (2, 2));
        assert_eq!(p.screen().display_cursor_position(), (4, 2));
        assert_eq!(p.screen().host_row(4), Some(2));
        assert_eq!(p.screen().host_row(1), None);
        assert_eq!(p.screen().scrollback(), 0);
        assert_eq!(p.screen().contents(), "2\n3\n4\n5\n$ ");
        p.screen_mut().set_scrollback(1);
        assert_eq!(p.screen().contents(), "1\n2\n3\n4\n5");
        p.screen_mut().set_scrollback(0);
        for rows in [6, 3, 5] {
            selected = Selection::resize_screen(p.screen_mut(), rows, 12, selected);
            assert_eq!(selected.unwrap().text(p.screen()), "5");
            assert_eq!(p.screen().display_cursor_position(), (rows - 1, 2));
        }
        p.process(b"\x1b[?1049h\x1b[Happ");
        assert_eq!(p.screen().display_cursor_position(), (0, 3));
        p.process(b"\x1b[?1049lcmd\r\nnext");
        assert_eq!(p.screen().contents(), "3\n4\n5\n$ cmd\nnext");
        p.process(b"\x1b[5;1Hlast\x1b[1;1H");
        assert!(p.screen().contents().ends_with("next\nlast"));
        p.process(b"\x1b[2J\x1b[Hclear");
        assert_eq!(p.screen().contents(), "clear");
    }

    #[test]
    fn resize_moves_selection_with_its_text_and_drops_offscreen_ends() {
        let mut p = vt100::Parser::new(4, 20, 40);
        p.process(b"first\r\nsecond\r\n12345678selected\r\n$ ");
        let s = p.screen_mut();
        let mut selection = Some(Selection::new((2, 8), (2, 15), false));
        for (height, width) in [(4, 10), (6, 12), (4, 20)] {
            selection = Selection::resize_screen(s, height, width, selection);
            assert_eq!(selection.unwrap().text(s), "selected");
        }
        assert!(Selection::resize_screen(s, 2, 10, selection).is_none());
    }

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
