//! Synchronous document reader. Copy each borrowed row into the host model
//! and accept the result only when the entire parse completed.
use super::{Document, Kind, Row, wire::*};
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

struct Output {
    rows: Vec<Row>,
    grid_widths: std::collections::BTreeMap<usize, Vec<usize>>,
    error: Option<String>,
    remaining: usize,
}

impl Output {
    fn copy(&mut self, field: Text<'_>, limit: usize) -> Option<String> {
        // SAFETY: fields are read inside their originating ABI callback.
        let text = unsafe { field.read(limit.min(self.remaining)) }?;
        self.remaining -= text.len();
        Some(text.to_owned())
    }

    fn accept(&mut self, item: Item<'_>) -> Option<()> {
        if self.error.is_some() {
            return None;
        }
        match item {
            Item::Row {
                title,
                text,
                path,
                line,
                end_line,
                depth,
                children,
                style,
            } => {
                if self.rows.len() >= MAX_ROWS
                    || depth > MAX_DEPTH
                    || children > MAX_ROWS
                    || line == 0
                    || line > MAX_BYTES + 1
                    || (end_line != 0 && !(line..=MAX_BYTES + 1).contains(&end_line))
                    || matches!(style, Style::Heading(n) if !(1..=6).contains(&n))
                {
                    return None;
                }
                let row = Row {
                    title: self.copy(title, MAX_BYTES)?,
                    text: self.copy(text, MAX_BYTES * 16)?,
                    path: self.copy(path, MAX_PATH)?,
                    line,
                    end_line: (end_line != 0).then_some(end_line),
                    depth,
                    children,
                    style,
                    links: Vec::new(),
                    grid: None,
                };
                self.rows.push(row);
            }
            Item::Link(name, target) => {
                if self.rows.last()?.links.len() >= MAX_LINKS {
                    return None;
                }
                let name = self.copy(name, MAX_BYTES)?;
                let target = self.copy(target, MAX_BYTES)?;
                if !(target.starts_with("https://") || target.starts_with("http://"))
                    || target.chars().any(char::is_control)
                {
                    return None;
                }
                self.rows.last_mut()?.links.push((name, target));
            }
            Item::Error(message) => {
                self.error = Some(self.copy(message, MAX_BYTES)?);
                return None;
            }
        }
        Some(())
    }

    fn grid(&mut self, part: grid::Part) -> Option<()> {
        let index = self.rows.len().checked_sub(1)?;
        let row = self.rows.last_mut()?;
        if self.error.is_some() || row.style != Style::Table {
            return None;
        }
        match part {
            grid::Part::Cell {
                header,
                start,
                end,
                align,
            } => {
                self.remaining = self.remaining.checked_sub(size_of::<grid::Cell>())?;
                let text = row.text.get(start..end)?;
                let grid = row.grid.get_or_insert_with(|| {
                    Box::new(grid::Grid {
                        header,
                        cells: Vec::new(),
                    })
                });
                // A page must always fit at least one row and a repeated
                // heading within the viewer's live cell budget.
                if grid.cells.len() >= grid::PAGE_CELLS / 2
                    || header != grid.header
                    || header > index
                    || grid.cells.last().is_some_and(|cell| start < cell.range.end)
                {
                    return None;
                }
                let widths = self.grid_widths.entry(header).or_default();
                if header == index {
                    widths.push(0);
                }
                let width = widths.get_mut(grid.cells.len())?;
                let longest = text
                    .lines()
                    .map(|line| line.chars().count())
                    .max()
                    .unwrap_or_default();
                *width = (*width).max(longest);
                grid.cells.push(grid::Cell {
                    range: start..end,
                    align,
                    marks: Vec::new(),
                });
            }
            grid::Part::Mark(mark) => {
                self.remaining = self.remaining.checked_sub(size_of::<grid::Mark>())?;
                let cell = row.grid.as_mut()?.cells.last_mut()?;
                let previous = cell.marks.last().map_or(cell.range.start, |m| m.end);
                if mark.start < previous || mark.start >= mark.end || mark.end > cell.range.end {
                    return None;
                }
                row.text.get(mark.start..mark.end)?;
                cell.marks.push(mark);
            }
        }
        Some(())
    }
}

/// # Safety
/// The provider returns the original context and valid strings. No other
/// callback or host code accesses this context until this call returns.
unsafe extern "C" fn emit(context: *mut c_void, item: Item<'_>) -> bool {
    // SAFETY: the provider invokes this callback synchronously and exclusively.
    unsafe { receive(context, |output| output.accept(item)) }
}

unsafe extern "C" fn emit_grid(context: *mut c_void, part: grid::Part) -> bool {
    // SAFETY: the grid callback shares the same exclusive context as emit.
    unsafe { receive(context, |output| output.grid(part)) }
}

unsafe fn receive(context: *mut c_void, apply: impl FnOnce(&mut Output) -> Option<()>) -> bool {
    // SAFETY: the provider invokes this callback synchronously and exclusively.
    let Some(output) = (unsafe { context.cast::<Output>().as_mut() }) else {
        return false;
    };
    if matches!(
        catch_unwind(AssertUnwindSafe(|| apply(output))),
        Ok(Some(()))
    ) {
        return true;
    }
    output.error.get_or_insert_with(|| "limit".into());
    false
}

pub(super) fn read(kind: Kind, src: &str) -> Result<Document, String> {
    if src.len() > MAX_BYTES {
        return Err("limit".into());
    }
    // SAFETY: v1 document providers export exactly the SDK Parse signature.
    let parse = unsafe { itinavis_plugins::native_symbol::<Parse>(kind.plugin(), SYMBOL) }
        .ok_or("plugin_unavailable")?;
    let mut output = Output {
        rows: Vec::new(),
        grid_widths: Default::default(),
        error: None,
        // Structured paths repeat parent names. Markdown tables may expand
        // small source cells into longer display separators.
        remaining: MAX_ROWS * MAX_PATH + 16 * MAX_BYTES,
    };
    let sink = Sink {
        context: std::ptr::from_mut(&mut output).cast(),
        emit,
    };
    // SAFETY: the optional grid reader adds only the synchronous cell callback.
    // The source and exclusive output slot outlive either parsing function.
    let success = unsafe {
        if let Some(rich) =
            itinavis_plugins::native_symbol::<grid::Parse>(kind.plugin(), grid::SYMBOL)
        {
            rich(src.as_ptr(), src.len(), sink, emit_grid)
        } else {
            parse(src.as_ptr(), src.len(), sink)
        }
    };
    if let Some(error) = output.error {
        return Err(error);
    }
    if !success {
        return Err("limit".into());
    }
    // SAFETY: this optional export has no borrowed data and returns flags by value.
    let mut outline =
        unsafe { itinavis_plugins::native_symbol::<OutlineOptions>(kind.plugin(), OUTLINE_SYMBOL) }
            .map(|options| options())
            .unwrap_or_default();
    outline.open &= output
        .rows
        .iter()
        .any(|r| matches!(r.style, Style::Heading(_)));
    Ok(Document {
        title: kind.name().to_owned(),
        rows: output.rows,
        grid_widths: output.grid_widths,
        outline,
        ..Document::default()
    })
}
