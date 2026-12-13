use csv::ReaderBuilder;
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet};
use std::io;

pub(super) const ROWS: usize = 48;
pub(super) const COLUMNS: usize = 12;

pub(super) struct Sample {
    pub format: &'static str,
    pub fields: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub columns: usize,
    pub more: bool,
}

pub(super) fn parse(bytes: &[u8], truncated: bool) -> io::Result<Sample> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if bytes.iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'{') {
        return json_lines(bytes, truncated);
    }
    let delimiter = b",;\t|"
        .iter()
        .copied()
        .max_by_key(|d| score(bytes, *d, truncated))
        .unwrap_or(b',');
    let bytes = records(bytes, delimiter, truncated);
    let mut rows = Vec::new();
    let mut columns = 0;
    let mut more = false;
    for record in csv(bytes, delimiter).records() {
        let row = record.map_err(|_| io::ErrorKind::InvalidData)?;
        if rows.len() == ROWS {
            more = true;
            break;
        }
        columns = columns.max(row.len());
        rows.push(
            row.iter()
                .take(COLUMNS)
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        );
    }
    // A delimited stream may be headerless. Preserve every first row,
    // distinguishing likely field names only by a horizontal rule.
    let fields = if rows.len() > 1 && likely_header(&rows[0], &rows[1]) {
        rows.remove(0)
    } else {
        Vec::new()
    };
    let format = match delimiter {
        _ if columns <= 1 => "Table",
        b'\t' => "TSV",
        b';' => "CSV (;)",
        b'|' => "PSV",
        _ => "CSV",
    };
    Ok(Sample {
        format,
        fields,
        rows,
        columns,
        more,
    })
}

fn likely_header(first: &[String], second: &[String]) -> bool {
    first.len() == second.len()
        && first.iter().collect::<BTreeSet<_>>().len() == first.len()
        && first
            .iter()
            .all(|cell| cell.chars().any(char::is_alphabetic))
        && second.iter().any(|cell| cell.trim().parse::<f64>().is_ok())
}

fn csv(bytes: &[u8], delimiter: u8) -> csv::Reader<&[u8]> {
    ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(bytes)
}

// csv accepts EOF inside a quoted field. Exclude the last partial record,
// including all its embedded line breaks, before handing it to the parser.
fn records(bytes: &[u8], delimiter: u8, truncated: bool) -> &[u8] {
    if !truncated {
        return bytes;
    }
    let mut end = 0;
    let mut quoted = false;
    let mut start = true;
    let mut it = bytes.iter().copied().enumerate().peekable();
    while let Some((i, c)) = it.next() {
        if quoted {
            if c == b'"' {
                if it.peek().is_some_and(|(_, c)| *c == b'"') {
                    it.next();
                } else {
                    quoted = false;
                }
            }
        } else if c == b'"' && start {
            quoted = true;
            start = false;
        } else if matches!(c, b'\r' | b'\n') {
            end = i + 1;
            start = true;
        } else {
            start = c == delimiter;
        }
    }
    &bytes[..end]
}

fn score(bytes: &[u8], delimiter: u8, truncated: bool) -> (bool, usize, bool, usize) {
    let mut reader = csv(records(bytes, delimiter, truncated), delimiter);
    let mut widths = reader.byte_records().take(16).flatten().map(|r| r.len());
    let first = widths.next().unwrap_or_default();
    let consistent = widths.filter(|n| *n == first).count();
    (first > 1, consistent, delimiter == b'\t', first)
}

fn json_lines(bytes: &[u8], truncated: bool) -> io::Result<Sample> {
    let bytes = if truncated {
        &bytes[..bytes.iter().rposition(|c| *c == b'\n').map_or(0, |i| i + 1)]
    } else {
        bytes
    };
    let text = str::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    let mut fields = Vec::new();
    let mut keys = BTreeSet::new();
    let mut rows = Vec::new();
    let mut more = false;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        if rows.len() == ROWS {
            more = true;
            break;
        }
        // Preserve the exact lexical form of large numbers and nested values.
        let row: BTreeMap<String, &RawValue> =
            serde_json::from_str(line).map_err(|_| io::ErrorKind::InvalidData)?;
        for name in row.keys() {
            if keys.insert(name.clone()) && fields.len() < COLUMNS {
                fields.push(name.clone());
            }
        }
        let mut values = Vec::new();
        for name in &fields {
            let value = match row.get(name).map(|v| v.get()) {
                None => String::new(),
                Some(s) if s.starts_with('"') => {
                    serde_json::from_str::<String>(s).map_err(|_| io::ErrorKind::InvalidData)?
                }
                Some(s) => s.to_owned(),
            };
            values.push(value);
        }
        rows.push(values);
    }
    Ok(Sample {
        format: "JSONL",
        fields,
        rows,
        columns: keys.len(),
        more,
    })
}
