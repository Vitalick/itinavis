use crate::{
    document::{MAX_ROWS, Row, Style},
    provider::Document,
};

pub fn child_path(parent: &str, key: &str) -> String {
    if !key.is_empty() && key.chars().all(|c| c.is_alphanumeric() || c == '_') {
        format!("{parent}.{key}")
    } else {
        format!("{parent}[{}]", serde_json::Value::String(key.to_owned()))
    }
}

pub fn key_row(parent: &Row, key: &str) -> Row {
    Row {
        title: key.to_owned(),
        depth: parent.depth + 1,
        path: child_path(&parent.path, key),
        line: parent.line,
        ..Row::default()
    }
}

pub fn index_row(parent: &Row, index: usize) -> Row {
    Row {
        title: format!("[{index}]"),
        depth: parent.depth + 1,
        path: format!("{}[{index}]", parent.path),
        line: parent.line,
        ..Row::default()
    }
}

pub fn group(doc: &mut Document, mut row: Row, len: usize, array: bool) -> Result<usize, String> {
    if len > MAX_ROWS.saturating_sub(doc.rows.len()) {
        return Err("limit".into());
    }
    row.style = Style::Group;
    row.children = len;
    row.text = if array {
        format!("[{len}]")
    } else {
        format!("{{{len}}}")
    };
    doc.push(row)
}
