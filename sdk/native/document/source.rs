use crate::document::Row;
use std::ops::Range;

// Parser offsets are byte positions. Pre-index the line breaks once.
pub struct Source<'a> {
    pub text: &'a str,
    breaks: Vec<usize>,
}
impl<'a> Source<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            breaks: text.match_indices('\n').map(|(i, _)| i).collect(),
        }
    }

    pub fn line(&self, byte: usize) -> usize {
        self.breaks.partition_point(|&b| b < byte) + 1
    }

    pub fn locate(&self, row: &mut Row, span: Range<usize>) {
        row.line = self.line(span.start);
        let last = self.line(span.end.saturating_sub(1));
        row.end_line = (last > row.line).then_some(last);
    }
}
