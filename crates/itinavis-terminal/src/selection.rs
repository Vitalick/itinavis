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

    /// Read full glyphs, join soft wraps and preserve hard line breaks.
    pub fn text(self, screen: &Screen) -> String {
        let (rows, cols) = screen.size();
        let mut text = String::new();
        for row in self.start.0..=self.end.0.min(rows.saturating_sub(1)) {
            if row > self.start.0 && (self.block || !screen.row_wrapped(row - 1)) {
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
            Selection::new((0, 0), (1, 3), true).text(s),
            "éa\u{301}cd\nEF"
        );
    }
}
