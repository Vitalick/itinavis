include!("../../../plugins/modules/json.rs");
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
use serde::de::{Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::ops::Range;
use tree::{group, index_row, key_row};

fn build(doc: &mut Document, src: &str) -> Result<(), String> {
    let source = Source::new(src);
    let raw = serde_json::from_str::<&RawValue>(src).map_err(|e| e.to_string())?;
    let root = Row {
        line: 1,
        path: "$".into(),
        ..Row::default()
    };
    json(doc, &source, root, raw, None)
}

impl Source<'_> {
    // &RawValue borrows its complete token directly from the input, including quotes.
    fn json_span(&self, raw: &RawValue) -> Range<usize> {
        let start = raw.get().as_ptr().addr() - self.text.as_ptr().addr();
        start..start + raw.get().len()
    }
}

// Borrow one level at a time. This keeps duplicate keys, escaped key positions and
// exact numeric literals, without constructing a recursively owned JSON tree.
struct Members;
impl<'de> Visitor<'de> for Members {
    type Value = Vec<(&'de RawValue, &'de RawValue)>;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON object")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut pairs = Vec::new();
        while let Some(pair) = map.next_entry()? {
            pairs.push(pair);
        }
        Ok(pairs)
    }
}

fn json(
    doc: &mut Document,
    src: &Source,
    mut row: Row,
    raw: &RawValue,
    key_offset: Option<usize>,
) -> Result<(), String> {
    let mut span = src.json_span(raw);
    if let Some(offset) = key_offset {
        // A property begins at the key, even if its value is on the next line.
        span.start = offset;
    }
    src.locate(&mut row, span);
    let text = raw.get();
    if text.starts_with('{') {
        let pairs = serde_json::Deserializer::from_str(text)
            .deserialize_map(Members)
            .map_err(|e| e.to_string())?;
        let i = group(doc, row, pairs.len(), false)?;
        for (key, value) in pairs {
            let name = serde_json::from_str::<String>(key.get()).map_err(|e| e.to_string())?;
            let child = key_row(&doc.rows[i], &name);
            json(doc, src, child, value, Some(src.json_span(key).start))?;
        }
    } else if text.starts_with('[') {
        let values = serde_json::from_str::<Vec<&RawValue>>(text).map_err(|e| e.to_string())?;
        let i = group(doc, row, values.len(), true)?;
        for (index, value) in values.into_iter().enumerate() {
            let child = index_row(&doc.rows[i], index);
            json(doc, src, child, value, None)?;
        }
    } else {
        row.text = text.to_owned();
        doc.push(row)?;
    }
    Ok(())
}
