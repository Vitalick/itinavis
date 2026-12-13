//! Navigable snapshots of the bounded VT scrollback. Match on worker threads
//! and verify the row still exists before highlighting the result.
use crate::Selection;
use regex::RegexBuilder;
use vt100::Screen;

#[derive(Clone, Debug)]
pub struct History(Vec<String>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub pattern: bool,
    pub case_sensitive: bool,
}

#[derive(Clone, Debug)]
pub struct Hit {
    row: usize,
    line: String,
    start: usize,
    end: usize,
}

impl History {
    pub fn capture(screen: &mut Screen) -> Self {
        let saved = screen.scrollback();
        screen.set_scrollback(usize::MAX);
        let max = screen.scrollback();
        let (height, width) = screen.size();
        let mut lines = Vec::with_capacity(max + usize::from(height));
        let mut offset = max;
        while offset > 0 {
            screen.set_scrollback(offset);
            let take = offset.min(usize::from(height));
            lines.extend(screen.rows(0, width).take(take));
            offset -= take;
        }
        screen.set_scrollback(0);
        lines.extend(screen.rows(0, width));
        screen.set_scrollback(saved);
        Self(lines)
    }

    pub fn text(&self) -> String {
        self.0.join("\n")
    }

    pub fn find(
        &self,
        query: &Query,
        previous: Option<&Hit>,
        backward: bool,
    ) -> Result<Option<Hit>, regex::Error> {
        if query.text.is_empty() || self.0.is_empty() {
            return Ok(None);
        }
        let pattern = if query.pattern {
            query.text.clone()
        } else {
            regex::escape(&query.text)
        };
        let regex = RegexBuilder::new(&pattern)
            .case_insensitive(!query.case_sensitive)
            .size_limit(1024 * 1024)
            .dfa_size_limit(1024 * 1024)
            .build()?;
        let n = self.0.len();
        let previous = previous.filter(|p| self.0.get(p.row) == Some(&p.line));
        let first = previous
            .map(|p| p.row)
            .unwrap_or(if backward { n - 1 } else { 0 });
        for step in 0..n + usize::from(previous.is_some()) {
            let row = if backward {
                (first + n - step) % n
            } else {
                (first + step) % n
            };
            let line = &self.0[row];
            let mut matches = regex.find_iter(line).filter(|m| {
                if m.is_empty() {
                    return false;
                }
                if step != 0 {
                    return true;
                }
                previous.is_none_or(|p| {
                    if backward {
                        m.start() < p.start
                    } else {
                        m.start() > p.start
                    }
                })
            });
            if let Some(m) = if backward {
                matches.last()
            } else {
                matches.next()
            } {
                return Ok(Some(Hit {
                    row,
                    line: line.clone(),
                    start: m.start(),
                    end: m.end(),
                }));
            }
        }
        Ok(None)
    }
}

impl Hit {
    /// Scroll the hit into view, preserving the old position if it went stale.
    pub fn select(&self, screen: &mut Screen) -> Option<Selection> {
        let old = screen.scrollback();
        let (height, width) = screen.size();
        screen.set_scrollback(usize::MAX);
        let max = screen.scrollback();
        let wanted = self.row.saturating_sub(usize::from(height) / 2).min(max);
        screen.set_scrollback(max - wanted);
        let row = (self.row - wanted) as u16;
        if screen.rows(0, width).nth(usize::from(row)).as_ref() != Some(&self.line) {
            screen.set_scrollback(old);
            return None;
        }
        let mut offset = 0;
        let mut first = None;
        let mut last = 0;
        for col in 0..width {
            let cell = screen.cell(row, col)?;
            if cell.is_wide_continuation() {
                continue;
            }
            let end = offset + cell.contents().len().max(1);
            if offset < self.end && end > self.start {
                first.get_or_insert(col);
                last = col + u16::from(cell.is_wide());
            }
            offset = end;
        }
        Some(Selection::new((row, first?), (row, last), false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_sensitivity_and_regex_are_independent() {
        let mut p = vt100::Parser::new(2, 32, 0);
        p.process("Тест тест т.ст".as_bytes());
        let history = History::capture(p.screen_mut());
        for (pattern, case_sensitive, expected) in [
            (false, true, "т.ст"),
            (true, false, "Тест"),
            (true, true, "тест"),
        ] {
            let query = Query {
                text: "т.ст".into(),
                pattern,
                case_sensitive,
            };
            let hit = history.find(&query, None, false).unwrap().unwrap();
            let selection = hit.select(p.screen_mut()).unwrap();
            assert_eq!(selection.text(p.screen()), expected);
        }
    }

    #[test]
    fn search_whole_history_in_both_directions_and_wrap() {
        let mut p = vt100::Parser::new(2, 20, 20);
        p.process("one\r\n猫 Тест тест\r\nthree\r\nfour\r\nlast".as_bytes());
        let screen = p.screen_mut();
        screen.set_scrollback(1);
        let snapshot = History::capture(screen);
        assert_eq!(screen.scrollback(), 1);
        assert_eq!(snapshot.text(), "one\n猫 Тест тест\nthree\nfour\nlast");
        let query = Query {
            text: "т.ст".into(),
            pattern: true,
            case_sensitive: false,
        };
        let a = snapshot.find(&query, None, false).unwrap().unwrap();
        assert_eq!(a.select(screen).unwrap().text(screen), "Тест");
        let b = snapshot.find(&query, Some(&a), true).unwrap().unwrap();
        assert_eq!(b.select(screen).unwrap().text(screen), "тест");
        assert_eq!(
            snapshot
                .find(&query, Some(&b), false)
                .unwrap()
                .unwrap()
                .start,
            a.start
        );
        assert!(
            snapshot
                .find(
                    &Query {
                        text: "[".into(),
                        ..query
                    },
                    None,
                    false
                )
                .is_err()
        );
    }
}
