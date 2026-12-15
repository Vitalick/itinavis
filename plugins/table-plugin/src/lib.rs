include!("../register.rs");

#[path = "../../../sdk/native/document.rs"]
pub mod document;
mod records;
use document::{
    MAX_BYTES, Text,
    table::{Item, Sink},
};
use unicode_width::UnicodeWidthStr;

/// # Safety
/// The caller lends immutable text and a synchronous sink for this call.
/// The sink may only use emitted strings during its callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_table_v1(
    source: Text<'_>,
    extension: Text<'_>,
    truncated: bool,
    sink: Sink,
) -> bool {
    if sink.context.is_null() {
        return false;
    }
    // SAFETY: both slices are lent by the caller for the entire call.
    let (Some(source), Some(extension)) = (unsafe { source.read(MAX_BYTES) }, unsafe {
        extension.read(1024)
    }) else {
        return false;
    };
    std::panic::catch_unwind(|| {
        // SAFETY: synchronous, bounded calls, stopped on the first rejection.
        let emit = |item: Item<'_>| unsafe { (sink.emit)(sink.context, item) };
        let header = sdk::setting("header").unwrap_or_else(|| "auto".into());
        let table = match records::parse(source, extension, truncated, &header) {
            Ok(table) => table,
            Err(message) => {
                emit(Item::Error(message.into()));
                return false;
            }
        };
        let width = match sdk::setting("cell_width").as_deref() {
            Some("16") => 16,
            Some("24") => 24,
            _ => 32,
        };
        if !emit(Item::Format(table.format.into())) {
            return false;
        }
        let mut widths = vec![6; table.fields.len()];
        for cells in std::iter::once(&table.fields).chain(table.rows.iter().map(|r| &r.cells)) {
            for (w, text) in widths.iter_mut().zip(cells) {
                *w = (*w).max(text.width().min(width));
            }
        }
        for (field, width) in table.fields.iter().zip(widths) {
            if !emit(Item::Column(field.as_str().into(), width)) {
                return false;
            }
        }
        for row in table.rows {
            if !emit(Item::Row(row.start, row.end)) {
                return false;
            }
            for cell in row.cells {
                if !emit(Item::Cell(cell.as_str().into())) {
                    return false;
                }
            }
        }
        true
    })
    .unwrap_or(false)
}
