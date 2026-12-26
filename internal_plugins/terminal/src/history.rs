//! Snapshot of the live VT screen and retained scrollback. Soft wraps occupy
//! multiple grid rows but do not insert a newline in searchable text.
use crate::Selection;
use std::ops::Range;
use vt100::Screen;

#[derive(Default)]
pub struct History {
    rows: Vec<Range<usize>>,
    text: String,
    max: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Highlight {
    pub row: u16,
    pub columns: Range<u16>,
    pub index: usize,
}

impl History {
    pub fn capture(screen: &mut Screen) -> Self {
        let saved = screen.scrollback();
        screen.set_scrollback(usize::MAX);
        let max = screen.scrollback();
        let (height, width) = screen.size();
        let mut rows = Vec::with_capacity(max + usize::from(height));
        let mut text = String::new();
        let mut offset = max;
        let mut wrapped = false;
        loop {
            screen.set_scrollback(offset);
            let take = if offset == 0 {
                usize::from(height)
            } else {
                offset.min(usize::from(height))
            };
            for (row, line) in screen.rows(0, width).take(take).enumerate() {
                if !wrapped && !rows.is_empty() {
                    text.push('\n');
                }
                let start = text.len();
                text.push_str(&line);
                rows.push(start..text.len());
                wrapped = screen.row_wrapped(row as u16);
            }
            if offset == 0 {
                break;
            }
            offset -= take;
        }
        screen.set_scrollback(saved);
        Self { rows, text, max }
    }

    /// Copy history retains the visual line breaks of the original command.
    pub fn text(&self) -> String {
        self.rows
            .iter()
            .map(|r| &self.text[r.clone()])
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn searchable_text(&self) -> &str {
        &self.text
    }

    pub fn reveal(&self, screen: &mut Screen, offset: usize) {
        let row = self
            .rows
            .partition_point(|r| r.start <= offset)
            .saturating_sub(1);
        let height = usize::from(screen.size().0);
        let top = self.max.saturating_sub(screen.scrollback());
        if !(top..top + height).contains(&row) {
            screen.set_scrollback(self.max.saturating_sub(row.saturating_sub(height / 2)));
        }
    }

    fn cells(&self, screen: &Screen, row: u16) -> impl Iterator<Item = (Range<usize>, Range<u16>)> {
        let i = self.max.saturating_sub(screen.scrollback()) + usize::from(row);
        let mut bytes = self.rows.get(i).cloned().unwrap_or_default();
        (0..screen.size().1).filter_map(move |col| {
            let cell = screen.cell(row, col)?;
            if cell.is_wide_continuation() || bytes.is_empty() {
                return None;
            }
            let start = bytes.start;
            bytes.start += cell.contents().len().max(1);
            Some((start..bytes.start, col..col + 1 + u16::from(cell.is_wide())))
        })
    }

    /// Capture byte boundaries once, before navigation starts moving the viewport.
    pub fn selection(&self, screen: &Screen, selected: Selection) -> Vec<Range<usize>> {
        let mut spans: Vec<Range<usize>> = Vec::new();
        for row in 0..screen.size().0 {
            let mut cells = self
                .cells(screen, row)
                .filter(|(_, cols)| cols.clone().any(|c| selected.contains(row, c)));
            if let Some((mut bytes, _)) = cells.next() {
                if let Some((last, _)) = cells.last() {
                    bytes.end = last.end;
                }
                if !selected.is_block()
                    && let Some(first) = spans.first_mut()
                {
                    first.end = bytes.end;
                } else {
                    spans.push(bytes);
                }
            }
        }
        spans
    }

    /// Only convert visible matches to grid columns. A UTF-8 scalar may be
    /// part of a combining sequence or occupy two terminal cells.
    pub fn highlights(&self, screen: &Screen, hits: &[Range<usize>]) -> Vec<Highlight> {
        let mut spans: Vec<Highlight> = Vec::new();
        if hits.is_empty() {
            return spans;
        }
        let top = self.max.saturating_sub(screen.scrollback());
        for row in 0..screen.size().0 {
            let Some(range) = self.rows.get(top + usize::from(row)) else {
                break;
            };
            let mut ix = hits.partition_point(|r| r.end <= range.start);
            if hits.get(ix).is_none_or(|hit| hit.start >= range.end) {
                continue;
            }
            for (bytes, cols) in self.cells(screen, row) {
                while hits.get(ix).is_some_and(|hit| hit.end <= bytes.start) {
                    ix += 1;
                }
                let Some(hit) = hits.get(ix) else {
                    break;
                };
                if hit.start >= range.end {
                    break;
                }
                if hit.start < bytes.end {
                    if let Some(last) = spans.last_mut()
                        && last.row == row
                        && last.index == ix
                    {
                        last.columns.end = cols.end;
                    } else {
                        spans.push(Highlight {
                            row,
                            columns: cols,
                            index: ix,
                        });
                    }
                }
            }
        }
        spans
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_whole_history_in_both_directions_and_wrap() {
        let mut p = vt100::Parser::new(2, 20, 20);
        p.process("one\r\n猫 Тест тест\r\nthree\r\nfour\r\nlast".as_bytes());
        let screen = p.screen_mut();
        screen.set_scrollback(1);
        let snapshot = History::capture(screen);
        assert_eq!(screen.scrollback(), 1);
        assert_eq!(snapshot.text(), "one\n猫 Тест тест\nthree\nfour\nlast");
        let text = snapshot.searchable_text();
        let hits = [4..7, 8..16, 17..25, text.len() - 4..text.len()];
        snapshot.reveal(screen, 4);
        let spans = snapshot.highlights(screen, &hits);
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0].columns, 0..2);
        assert_eq!(spans[1].columns, 3..7);
        let selection = snapshot.selection(screen, Selection::new((1, 1), (1, 6), false));
        assert_eq!(&text[selection[0].clone()], "猫 Тест");
        snapshot.reveal(screen, hits[3].start);
        assert_eq!(snapshot.highlights(screen, &hits)[0].index, 3);
        snapshot.reveal(screen, 4);
        assert_eq!(snapshot.highlights(screen, &hits), spans);
    }
    #[test]
    fn soft_wraps_are_searchable_and_blocks_do_not_capture_neighbors() {
        let mut p = vt100::Parser::new(3, 5, 20);
        p.process(b"abcdefgh\r\nabc");
        let snapshot = History::capture(p.screen_mut());
        assert_eq!(snapshot.searchable_text(), "abcdefgh\nabc");
        assert_eq!(snapshot.text(), "abcde\nfgh\nabc");
        assert_eq!(
            snapshot.selection(p.screen(), Selection::new((0, 1), (2, 2), true)),
            [1..3, 6..8, 10..12]
        );
        let hits = [3..7, 7..10];
        assert_eq!(snapshot.highlights(p.screen(), &hits).len(), 4);
    }
}
