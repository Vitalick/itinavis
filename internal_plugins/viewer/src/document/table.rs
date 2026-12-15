//! Host side of the table ABI. Source positions refer to the unfiltered,
//! unsorted document so selecting a result always jumps to the right text.
use super::{Document, Kind, Row, wire::*};
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use table::{Item, MAX_COLUMNS, MAX_WIDTH, Parse, SYMBOL, Sink};

#[derive(Debug)]
pub struct Column {
    pub title: String,
    pub width: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TableSort {
    pub column: usize,
    pub descending: bool,
}

#[derive(Default, Debug)]
pub struct Table {
    pub columns: Vec<Column>,
    pub cells: Vec<Vec<String>>,
}

impl Table {
    pub fn visible(&self, query: &str, sort: Option<TableSort>) -> Vec<usize> {
        let query = query.to_lowercase();
        let mut rows = (0..self.cells.len())
            .filter(|&i| {
                query.is_empty()
                    || self.cells[i]
                        .iter()
                        .any(|cell| cell.to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        let Some(sort) = sort else { return rows };
        // Sort numerically only for homogeneous numeric columns. Choosing this
        // per comparison would produce a non-transitive order for mixed data.
        let cell = |i: usize| self.cells[i].get(sort.column).map_or("", |v| v.trim());
        let number = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
        let numeric = rows
            .iter()
            .all(|&i| cell(i).is_empty() || number(cell(i)).is_some());
        rows.sort_by(|&a, &b| {
            let (a, b) = (cell(a), cell(b));
            if a.is_empty() || b.is_empty() {
                return a.is_empty().cmp(&b.is_empty());
            }
            let order = if numeric {
                number(a).unwrap().total_cmp(&number(b).unwrap())
            } else {
                a.cmp(b)
            };
            if sort.descending {
                order.reverse()
            } else {
                order
            }
        });
        rows
    }
}

struct Output {
    doc: Document,
    table: Table,
    remaining: usize,
    error: Option<String>,
}

impl Output {
    fn copy(&mut self, field: Text<'_>, limit: usize) -> Option<String> {
        // SAFETY: the provider lends all fields until the callback returns.
        let value = unsafe { field.read(self.remaining.min(limit)) }?;
        self.remaining -= value.len();
        Some(value.to_owned())
    }

    fn accept(&mut self, item: Item<'_>) -> Option<()> {
        if self.error.is_some() {
            return None;
        }
        match item {
            Item::Format(text) if self.doc.title.is_empty() => {
                self.doc.title = self.copy(text, 64)?;
            }
            Item::Column(title, width)
                if self.doc.rows.is_empty()
                    && (1..=MAX_WIDTH).contains(&width)
                    && self.table.columns.len() < MAX_COLUMNS =>
            {
                let title = self.copy(title, MAX_BYTES)?;
                self.table.columns.push(Column { title, width });
            }
            Item::Row(line, end)
                if self.doc.rows.len() < MAX_ROWS
                    && line > 0
                    && (line..=MAX_BYTES + 1).contains(&end) =>
            {
                self.doc.rows.push(Row {
                    line,
                    end_line: Some(end),
                    style: Style::Table,
                    ..Row::default()
                });
                self.table.cells.push(Vec::new());
            }
            Item::Cell(value) if self.table.cells.last()?.len() < self.table.columns.len() => {
                let value = self.copy(value, MAX_BYTES)?;
                self.table.cells.last_mut()?.push(value);
            }
            Item::Error(reason) => {
                self.error = Some(self.copy(reason, 128)?);
                return None;
            }
            _ => return None,
        }
        Some(())
    }
}

/// # Safety
/// The caller returns the exclusive context pointer and valid fields lent
/// synchronously by the native provider.
unsafe extern "C" fn emit(context: *mut c_void, item: Item<'_>) -> bool {
    // SAFETY: read and written only in this callback.
    let Some(output) = (unsafe { context.cast::<Output>().as_mut() }) else {
        return false;
    };
    if matches!(
        catch_unwind(AssertUnwindSafe(|| output.accept(item))),
        Ok(Some(()))
    ) {
        return true;
    }
    output.error.get_or_insert_with(|| "limit".into());
    false
}

pub(super) fn read(source: &str, extension: &str, truncated: bool) -> Result<Document, String> {
    if source.len() > MAX_BYTES {
        return Err("limit".into());
    }
    // SAFETY: v1 table plugins implement this exact signature.
    let parse = unsafe { itinavis_plugins::native_symbol::<Parse>(Kind::Table.plugin(), SYMBOL) }
        .ok_or("plugin_unavailable")?;
    let mut output = Output {
        doc: Document::default(),
        table: Table::default(),
        remaining: MAX_BYTES * 2,
        error: None,
    };
    let sink = Sink {
        context: std::ptr::from_mut(&mut output).cast(),
        emit,
    };
    // SAFETY: input and the exclusive output pointer remain live through the call.
    let ok = unsafe { parse(source.into(), extension.into(), truncated, sink) };
    if let Some(reason) = output.error {
        return Err(reason);
    }
    if !ok || output.doc.title.is_empty() {
        return Err("invalid".into());
    }
    output.doc.table = Some(output.table);
    Ok(output.doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_numeric_sort_keeps_source_indices_and_missing_values_last() {
        let table = Table {
            columns: vec![],
            cells: vec![
                vec!["10".into()],
                vec!["2".into()],
                vec![],
                vec!["2".into()],
            ],
        };
        let mut sort = TableSort {
            column: 0,
            descending: false,
        };
        assert_eq!(table.visible("", Some(sort)), [1, 3, 0, 2]);
        sort.descending = true;
        assert_eq!(table.visible("", Some(sort)), [0, 1, 3, 2]);
    }

    #[test]
    fn filtering_includes_hidden_suffixes_and_all_columns() {
        let table = Table {
            columns: vec![],
            cells: vec![
                vec!["a".into()],
                vec!["z".into(), format!("{} Найти", "x".repeat(90))],
            ],
        };
        assert_eq!(table.visible("найти", None), [1]);
    }
}
