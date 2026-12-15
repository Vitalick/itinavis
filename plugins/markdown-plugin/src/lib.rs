include!("../register.rs");
#[path = "../../../sdk/native/document.rs"]
pub mod document;
#[path = "../../../sdk/native/document/provider.rs"]
mod provider;
use provider::Document;
#[path = "../../../sdk/native/document/source.rs"]
mod source;
use source::Source;

use document::{MAX_BYTES, MAX_DEPTH, MAX_LINKS, Row, Style, grid};
use pulldown_cmark::{
    Alignment, CodeBlockKind, Event as MdEvent, Options, Parser as MdParser, Tag, TagEnd,
};

/// # Safety
/// The host lends the same live input and synchronous context to both sinks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_document_grid_v1(
    bytes: *const u8,
    len: usize,
    sink: document::Sink,
    cells: grid::Emit,
) -> bool {
    // SAFETY: all parts are emitted within this one call.
    unsafe { provider::parse(bytes, len, sink, Some(cells)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn itinavis_outline_v1() -> document::Outline {
    document::Outline {
        open: sdk::setting_bool("outline").unwrap_or(false),
        line_numbers: sdk::setting_bool("line_numbers").unwrap_or(true),
    }
}

fn build(doc: &mut Document, src: &str) -> Result<(), String> {
    markdown(
        doc,
        &Source::new(src.strip_prefix('\u{feff}').unwrap_or(src)),
    )
}

fn flush(doc: &mut Document, row: &mut Row) -> Result<(), String> {
    let mut row = std::mem::take(row);
    if !row.text.is_empty() || !row.links.is_empty() || row.grid.is_some() {
        if row.style == Style::Code && row.text.ends_with('\n') {
            row.text.pop();
        }
        doc.push(row)?;
    }
    Ok(())
}

// The event iterator uses a flat arena. Both traversal and dropping a rejected
// document stay independent of the input's nesting depth on the call stack.
fn markdown(doc: &mut Document, src: &Source) -> Result<(), String> {
    let flags = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_GFM;
    let mut depth = 0usize;
    let mut quotes = 0usize;
    let mut images = 0usize;
    let mut lists = Vec::new();
    let mut link = None;
    let mut link_bytes = 0;
    let mut columns = Vec::new();
    let mut header = 0;
    let mut cell_budget = MAX_BYTES;
    let mut marks = Vec::<u8>::new();
    let mut row = Row::default();
    for (event, span) in MdParser::new_ext(src.text, flags).into_offset_iter() {
        if let MdEvent::Start(_) = event {
            depth += 1;
            if depth > MAX_DEPTH {
                return Err("limit".into());
            }
        }
        if let MdEvent::End(tag) = event {
            depth -= 1;
            match tag {
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::CodeBlock
                | TagEnd::HtmlBlock
                | TagEnd::Item
                | TagEnd::TableHead
                | TagEnd::TableRow => flush(doc, &mut row)?,
                TagEnd::TableCell => {
                    if let Some(cell) = row.grid.as_mut().and_then(|g| g.cells.last_mut()) {
                        cell.range.end = row.text.len();
                    }
                }
                TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough => {
                    marks.pop();
                }
                TagEnd::List(_) => {
                    lists.pop();
                }
                TagEnd::BlockQuote(_) => quotes -= 1,
                TagEnd::Image => images -= 1,
                TagEnd::Link => {
                    if let Some((start, url)) = link.take() {
                        row.links.push((row.text[start..].to_owned(), url));
                    }
                }
                _ => {}
            }
            continue;
        }
        // Tight lists lack a paragraph start. Flush their text before nested blocks.
        if matches!(
            event,
            MdEvent::Start(Tag::List(_) | Tag::Table(_) | Tag::BlockQuote(_))
        ) {
            flush(doc, &mut row)?;
        }
        match event {
            MdEvent::Start(Tag::List(number)) => {
                lists.push(number);
                continue;
            }
            MdEvent::Start(Tag::BlockQuote(_)) => {
                quotes += 1;
                continue;
            }
            MdEvent::Start(Tag::Table(align)) => {
                columns = align;
                header = doc.rows.len();
                continue;
            }
            _ => {}
        }
        if row.line == 0 {
            row.style = if quotes > 0 {
                Style::Quote
            } else {
                Style::Paragraph
            };
            row.depth = lists.len() + quotes.saturating_sub(1);
            src.locate(&mut row, span.clone());
        }
        let inline_code = matches!(event, MdEvent::Code(_));
        match event {
            MdEvent::Start(Tag::Item) => {
                row.title = match lists.last_mut() {
                    Some(Some(n)) => {
                        let label = format!("{n}.");
                        *n = n.saturating_add(1);
                        label
                    }
                    _ => "•".into(),
                };
            }
            MdEvent::Start(Tag::Paragraph) => src.locate(&mut row, span),
            MdEvent::Start(Tag::Heading { level, .. }) => row.style = Style::Heading(level as u8),
            MdEvent::Start(Tag::CodeBlock(kind)) => {
                row.style = Style::Code;
                if let CodeBlockKind::Fenced(info) = kind
                    && !info.is_empty()
                {
                    row.title = info.into_string();
                }
            }
            MdEvent::Start(Tag::HtmlBlock) => row.style = Style::Code,
            MdEvent::Start(Tag::TableHead | Tag::TableRow) => {
                row.style = Style::Table;
                row.grid = Some(Box::new(grid::Grid {
                    header,
                    cells: Vec::new(),
                }));
            }
            MdEvent::Start(Tag::TableCell) => {
                // GFM fills in absent trailing cells. Bound that expansion
                // even for very wide tables with many short rows.
                cell_budget = cell_budget.checked_sub(1).ok_or("limit")?;
                let cells = &mut row.grid.as_mut().ok_or("invalid")?.cells;
                if !cells.is_empty() {
                    row.text.push_str("   │   ");
                }
                let align = match columns.get(cells.len()) {
                    Some(Alignment::Center) => grid::Align::Center,
                    Some(Alignment::Right) => grid::Align::Right,
                    _ => grid::Align::Left,
                };
                cells.push(grid::Cell {
                    range: row.text.len()..row.text.len(),
                    align,
                    marks: Vec::new(),
                });
            }
            MdEvent::Start(tag @ (Tag::Strong | Tag::Emphasis | Tag::Strikethrough)) => {
                let bit = match tag {
                    Tag::Strong => grid::BOLD,
                    Tag::Emphasis => grid::ITALIC,
                    _ => grid::STRIKE,
                };
                marks.push(marks.last().copied().unwrap_or_default() | bit);
            }
            MdEvent::Start(Tag::Image { .. }) => images += 1,
            MdEvent::Start(Tag::Link { dest_url, .. })
                if images == 0
                    && row.links.len() < MAX_LINKS
                    && (dest_url.starts_with("https://") || dest_url.starts_with("http://"))
                    && !dest_url.chars().any(char::is_control) =>
            {
                // A reference definition can be reused by thousands of small links.
                link_bytes += dest_url.len();
                if link_bytes > MAX_BYTES {
                    return Err("limit".into());
                }
                link = Some((row.text.len(), dest_url.into_string()));
            }
            MdEvent::TaskListMarker(checked) => row.title = if checked { "☑" } else { "☐" }.into(),
            MdEvent::InlineHtml(s)
                if row.grid.is_some()
                    && matches!(s.to_ascii_lowercase().as_str(), "<br>" | "<br />" | "<br/>") =>
            {
                row.text.push('\n');
            }
            MdEvent::Text(s) | MdEvent::Code(s) | MdEvent::Html(s) | MdEvent::InlineHtml(s) => {
                let start = row.text.len();
                row.text.push_str(&s);
                if let Some(cell) = row.grid.as_mut().and_then(|g| g.cells.last_mut()) {
                    let mut flags = marks.last().copied().unwrap_or_default();
                    if inline_code {
                        flags |= grid::CODE;
                    }
                    if (flags != 0 || link.is_some()) && start < row.text.len() {
                        cell.marks.push(grid::Mark {
                            start,
                            end: row.text.len(),
                            flags,
                            link: if link.is_some() {
                                (row.links.len() + 1) as u8
                            } else {
                                0
                            },
                        });
                    }
                }
            }
            MdEvent::SoftBreak => row.text.push(' '),
            MdEvent::HardBreak => row.text.push('\n'),
            MdEvent::Rule => {
                row.text = "────────".into();
                flush(doc, &mut row)?;
            }
            _ => {}
        }
    }
    flush(doc, &mut row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_cells_follow_the_parser_including_escaped_pipes_and_empty_values() {
        let src = "# Тест\n\n| A | B | C |\n|:--|:-:|--:|\n| **я\\|ты** | x   │   y | 42 |\n| a<br>b ||\n";
        let mut doc = Document::default();
        build(&mut doc, src).unwrap();
        assert_eq!(doc.rows.len(), 4);
        let row = &doc.rows[2];
        let grid = row.grid.as_ref().unwrap();
        assert_eq!((grid.header, row.line), (1, 5));
        assert_eq!(grid.cells.len(), 3);
        let [a, b, c] = [&grid.cells[0], &grid.cells[1], &grid.cells[2]];
        assert_eq!(&row.text[a.range.clone()], "я|ты");
        assert_eq!(&row.text[b.range.clone()], "x   │   y");
        assert_eq!(&row.text[c.range.clone()], "42");
        assert_eq!(a.marks[0].flags, grid::BOLD);
        assert_eq!(b.align, grid::Align::Center);
        assert_eq!(c.align, grid::Align::Right);
        let row = &doc.rows[3];
        let cells = &row.grid.as_ref().unwrap().cells;
        assert_eq!(&row.text[cells[0].range.clone()], "a\nb");
        assert!(cells[1].range.is_empty() && cells[2].range.is_empty());
    }

    #[test]
    fn outline_uses_real_headings_their_nesting_and_original_positions() {
        let src = "\u{feff}# Введение ###\r\n\r\n## C#\r\n~~~\n# code\n~~~\n\n**End**\n===\n";
        let mut document = Document::default();
        build(&mut document, src).unwrap();
        let entries = document
            .rows
            .iter()
            .filter_map(|row| match row.style {
                Style::Heading(depth) => Some((depth, row.line, row.text.as_str())),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(entries, [(1, 1, "Введение"), (2, 3, "C#"), (1, 8, "End")]);
        assert!(itinavis_outline_v1().line_numbers);
        assert!(!itinavis_outline_v1().open);
    }
}
