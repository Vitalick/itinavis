include!("../../../plugins/modules/toml.rs");
#[path = "../../../sdk/native/document.rs"]
pub mod document;
#[path = "../../../sdk/native/document/provider.rs"]
mod provider;
use provider::Document;
#[path = "../../../sdk/native/document/source.rs"]
mod source;
use source::Source;
#[path = "../../../sdk/native/document/tree.rs"]
pub mod tree;

use document::Row;
use toml_edit::{ImDocument, Item, TableLike, Value};
use tree::{group, index_row, key_row};

fn build(doc: &mut Document, src: &str) -> Result<(), String> {
    let source = Source::new(src);
    let data = ImDocument::parse(src).map_err(|e| {
        let line = e.span().map_or(1, |s| source.line(s.start));
        format!("{line} · {}", e.message())
    })?;
    let root = Row {
        line: 1,
        path: "$".into(),
        ..Row::default()
    };
    table(doc, &source, root, data.as_table())
}

fn table(doc: &mut Document, src: &Source, row: Row, items: &dyn TableLike) -> Result<(), String> {
    let i = group(doc, row, items.len(), false)?;
    for (name, value) in items.iter() {
        let mut child = key_row(&doc.rows[i], name);
        let key = items.key(name).and_then(|k| k.span());
        if let Some(mut span) = value.span().or_else(|| key.clone()) {
            if let Some(key) = key {
                span.start = span.start.min(key.start);
            }
            src.locate(&mut child, span);
        }
        match value {
            Item::Table(t) => table(doc, src, child, t)?,
            Item::ArrayOfTables(tables) => {
                let parent = group(doc, child, tables.len(), true)?;
                for (j, t) in tables.iter().enumerate() {
                    let mut entry = index_row(&doc.rows[parent], j);
                    if let Some(span) = t.span() {
                        src.locate(&mut entry, span);
                    }
                    table(doc, src, entry, t)?;
                }
            }
            Item::Value(v) => toml_value(doc, src, child, v)?,
            Item::None => {}
        }
    }
    Ok(())
}

fn toml_value(doc: &mut Document, src: &Source, mut row: Row, value: &Value) -> Result<(), String> {
    match value {
        Value::Array(values) => {
            let i = group(doc, row, values.len(), true)?;
            for (j, v) in values.iter().enumerate() {
                let mut child = index_row(&doc.rows[i], j);
                if let Some(span) = v.span() {
                    src.locate(&mut child, span);
                }
                toml_value(doc, src, child, v)?;
            }
        }
        Value::InlineTable(t) => table(doc, src, row, t)?,
        _ => {
            // ImDocument retains original spelling for dates, inf, nan and base-prefixed integers.
            row.text = value
                .span()
                .and_then(|s| src.text.get(s))
                .ok_or("limit")?
                .to_owned();
            doc.push(row)?;
        }
    }
    Ok(())
}
