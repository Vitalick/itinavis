use super::sample::{COLUMNS, Sample};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

fn cell(value: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut width = 0;
    for g in value.graphemes(true) {
        let s = match g {
            "\n" | "\r\n" | "\r" => "↵",
            "\t" => "⇥",
            s if s.chars().any(char::is_control) => "�",
            other => other,
        };
        let w = s.width();
        if width + w > limit || out.len() + s.len() > 128 {
            out.push('…');
            break;
        }
        out.push_str(s);
        width += w;
    }
    out
}

pub(super) fn table(sample: &Sample, truncated: bool, limit: usize) -> String {
    let n = sample.columns.min(COLUMNS);
    if n == 0 {
        return if truncated {
            "No complete records in the preview".into()
        } else {
            "No columns".into()
        };
    }
    let mut rows = Vec::new();
    let mut widths = vec![1; n];
    for values in std::iter::once(&sample.fields)
        .filter(|v| !v.is_empty())
        .chain(sample.rows.iter())
    {
        let mut row = Vec::new();
        for (i, width) in widths.iter_mut().enumerate() {
            let text = values.get(i).map_or_else(String::new, |s| cell(s, limit));
            *width = (*width).max(text.width());
            row.push(text);
        }
        rows.push(row);
    }
    let mut body = String::new();
    for (i, row) in rows.iter().enumerate() {
        let start = body.len();
        for (col, text) in row.iter().enumerate() {
            if col > 0 {
                body.push_str(" │ ");
            }
            body.push_str(text);
            if col + 1 < n {
                body.push_str(&" ".repeat(widths[col] - text.width()));
            }
        }
        body.push('\n');
        if body.len() > itinavis_viewer_sdk::OUTPUT_LIMIT - 512 {
            body.truncate(start);
            let count = i.saturating_sub(usize::from(!sample.fields.is_empty()));
            body.push_str(&format!("\nSample · {count} rows\n"));
            return body;
        }
        if i == 0 && !sample.fields.is_empty() {
            body.push_str(
                &widths
                    .iter()
                    .map(|n| "─".repeat(*n))
                    .collect::<Vec<_>>()
                    .join("─┼─"),
            );
            body.push('\n');
        }
    }
    if sample.columns > n {
        body.push_str(&format!("\n{n} / {} columns shown\n", sample.columns));
    }
    if sample.more || truncated {
        body.push_str(&format!("\nSample · {} rows\n", sample.rows.len()));
    }
    body
}

#[test]
fn configured_width_keeps_whole_graphemes() {
    assert_eq!(cell("abcde", 4), "abcd…");
    assert_eq!(cell("a界b", 3), "a界…");
}
