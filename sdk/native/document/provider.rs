//! Provider-side model and export shared by native document readers.
use crate::document::{Item, MAX_BYTES, MAX_DEPTH, MAX_PATH, MAX_ROWS, Row, Sink, grid};

#[derive(Default)]
pub struct Document {
    pub rows: Vec<Row>,
}

impl Document {
    pub fn push(&mut self, row: Row) -> Result<usize, String> {
        if self.rows.len() >= MAX_ROWS || row.depth > MAX_DEPTH || row.path.len() > MAX_PATH {
            return Err("limit".into());
        }
        let index = self.rows.len();
        self.rows.push(row);
        Ok(index)
    }
}

/// # Safety
/// The caller lends immutable input and an exclusive sink for this call.
/// The sink must consume each item synchronously without retaining pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_document_v1(bytes: *const u8, len: usize, sink: Sink) -> bool {
    // SAFETY: v1 readers use the original row-only sink.
    unsafe { parse(bytes, len, sink, None) }
}

/// # Safety
/// Same as `itinavis_document_v1`. The optional grid callback shares the
/// row sink's context and must consume borrowed data synchronously.
pub unsafe fn parse(bytes: *const u8, len: usize, sink: Sink, grid: Option<grid::Emit>) -> bool {
    if bytes.is_null() || sink.context.is_null() || len > MAX_BYTES {
        return false;
    }
    // SAFETY: the caller keeps the bounded input live and immutable.
    let Ok(src) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(bytes, len) }) else {
        return false;
    };
    std::panic::catch_unwind(|| {
        // SAFETY: the host lends a valid callback until this function returns.
        let emit = |item: Item<'_>| unsafe { (sink.emit)(sink.context, item) };
        let mut doc = Document::default();
        if let Err(message) = crate::build(&mut doc, src) {
            emit(Item::Error(message.as_str().into()));
            return false;
        }
        for row in doc.rows {
            if !emit(Item::Row {
                title: row.title.as_str().into(),
                text: row.text.as_str().into(),
                path: row.path.as_str().into(),
                line: row.line,
                end_line: row.end_line.unwrap_or(0),
                depth: row.depth,
                children: row.children,
                style: row.style,
            }) {
                return false;
            }
            if let (Some(callback), Some(grid)) = (grid, row.grid) {
                // SAFETY: callbacks share the live context of this invocation.
                let part = |value| unsafe { callback(sink.context, value) };
                for cell in grid.cells {
                    if !part(grid::Part::Cell {
                        header: grid.header,
                        start: cell.range.start,
                        end: cell.range.end,
                        align: cell.align,
                    }) {
                        return false;
                    }
                    for mark in cell.marks {
                        if !part(grid::Part::Mark(mark)) {
                            return false;
                        }
                    }
                }
            }
            for (name, url) in row.links {
                if !emit(Item::Link(name.as_str().into(), url.as_str().into())) {
                    return false;
                }
            }
        }
        true
    })
    .unwrap_or(false)
}
