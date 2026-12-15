//! Parse only complete records from a bounded preview. Keep source positions
//! and unabridged values for navigation, search and numeric sorting.
use crate::document::{MAX_ROWS, table::MAX_COLUMNS};
use csv::ReaderBuilder;
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub struct Record {
    pub start: usize,
    pub end: usize,
    pub cells: Vec<String>,
}

#[derive(Debug)]
pub struct Table {
    pub format: &'static str,
    pub fields: Vec<String>,
    pub rows: Vec<Record>,
}

const INVALID: &str = "invalid";
const LIMIT: &str = "limit";

pub fn parse(
    source: &str,
    extension: &str,
    truncated: bool,
    header: &str,
) -> Result<Table, &'static str> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let bytes = source.as_bytes();
    let extension = extension.to_ascii_lowercase();
    if matches!(extension.as_str(), "jsonl" | "ndjson")
        || (!matches!(extension.as_str(), "csv" | "tsv") && source.trim_start().starts_with('{'))
    {
        return json_lines(source, truncated);
    }
    let delimiter = if extension == "tsv" {
        b'\t'
    } else {
        b"|;\t,"
            .iter()
            .copied()
            .max_by_key(|d| score(bytes, *d, truncated))
            .unwrap_or(b',')
    };
    let bytes = records(bytes, delimiter, truncated);
    let mut rows = Vec::new();
    let mut columns = 0;
    let mut line = 1;
    let mut offset = 0;
    for record in csv(bytes, delimiter).records() {
        let row = record.map_err(|_| INVALID)?;
        if rows.len() == MAX_ROWS || row.len() > MAX_COLUMNS {
            return Err(LIMIT);
        }
        // csv positions may include the LF of the preceding CRLF and blank
        // lines. Count source line breaks exactly as the editor does.
        let mut start = row.position().ok_or(INVALID)?.byte() as usize;
        while matches!(bytes.get(start), Some(b'\r' | b'\n')) {
            start += 1;
        }
        line += bytes[offset..start].iter().filter(|&&b| b == b'\n').count();
        offset = start;
        columns = columns.max(row.len());
        rows.push(Record {
            start: line,
            end: line + row.as_slice().matches('\n').count(),
            cells: row.iter().map(str::to_owned).collect(),
        });
    }
    let has_header = match header {
        "none" => false,
        "first" => !rows.is_empty(),
        _ => rows.len() > 1 && likely_header(&rows[0].cells, &rows[1].cells),
    };
    let mut fields = if has_header {
        rows.remove(0).cells
    } else {
        Vec::new()
    };
    fields.resize(columns, String::new());
    let format = match delimiter {
        b'\t' => "TSV",
        b';' => "CSV (;)",
        b'|' => "PSV",
        _ => "CSV",
    };
    Ok(Table {
        format,
        fields,
        rows,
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

fn json_lines(source: &str, truncated: bool) -> Result<Table, &'static str> {
    let source = if truncated {
        &source[..source.rfind('\n').map_or(0, |i| i + 1)]
    } else {
        source
    };
    let mut fields = Vec::new();
    let mut columns = BTreeMap::new();
    let mut rows = Vec::new();
    for (i, line) in source.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if rows.len() == MAX_ROWS {
            return Err(LIMIT);
        }
        // Preserve the exact lexical form of large numbers and nested values.
        let row: BTreeMap<String, &RawValue> = serde_json::from_str(line).map_err(|_| INVALID)?;
        let mut cells = Vec::new();
        for (name, value) in row {
            let index = *columns.entry(name.clone()).or_insert_with(|| {
                fields.push(name);
                fields.len() - 1
            });
            if index >= MAX_COLUMNS {
                return Err(LIMIT);
            }
            if cells.len() <= index {
                cells.resize(index + 1, String::new());
            }
            cells[index] = if value.get().starts_with('"') {
                serde_json::from_str(value.get()).map_err(|_| INVALID)?
            } else {
                value.get().to_owned()
            };
        }
        rows.push(Record {
            start: i + 1,
            end: i + 1,
            cells,
        });
    }
    Ok(Table {
        format: "JSONL",
        fields,
        rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_fields_and_multiline_positions() {
        let text = "\u{FEFF}id,name,comment\r\n\r\n1,\"Женя, Б.\",\"first\r\nsecond \"\"line\"\"\"\r\n2,a,b\r\n";
        let table = parse(text, "csv", false, "auto").unwrap();
        assert_eq!(table.fields, ["id", "name", "comment"]);
        assert_eq!(
            table.rows[0].cells,
            ["1", "Женя, Б.", "first\r\nsecond \"line\""]
        );
        assert_eq!((table.rows[0].start, table.rows[0].end), (3, 4));
        assert_eq!(table.rows[1].start, 5);
    }

    #[test]
    fn delimiters_first_record_and_truncated_quoted_tail() {
        let text = "a;b\n1;3,5\n2;\"first\npartial\n";
        let table = parse(text, "csv", true, "none").unwrap();
        assert_eq!(table.format, "CSV (;)");
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[1].cells, ["1", "3,5"]);
        let tsv = parse("name\tcity\nDoe, A.\tBerlin\n", "TSV", false, "first").unwrap();
        assert_eq!(tsv.fields, ["name", "city"]);
        assert_eq!(tsv.rows[0].cells, ["Doe, A.", "Berlin"]);
    }

    #[test]
    fn sparse_json_preserves_numbers_nested_values_and_source_lines() {
        let source = "{\"x\":123456789012345678901}\n\n{\"y\":{\"a\":2}}\n{\"z\":";
        let table = parse(source, "ndjson", true, "auto").unwrap();
        assert_eq!(table.fields, ["x", "y"]);
        assert_eq!(table.rows[0].cells, ["123456789012345678901"]);
        assert_eq!(table.rows[1].cells, ["", "{\"a\":2}"]);
        assert_eq!(table.rows[1].start, 3);
        assert_eq!(parse(source, "jsonl", false, "auto").unwrap_err(), INVALID);
    }

    #[test]
    fn limits_are_explicit_and_never_drop_columns_silently() {
        assert_eq!(
            parse(&"0,".repeat(MAX_COLUMNS), "csv", false, "auto").unwrap_err(),
            LIMIT
        );
        assert_eq!(
            parse(&"0\n".repeat(MAX_ROWS + 1), "csv", false, "auto").unwrap_err(),
            LIMIT
        );
    }
}
