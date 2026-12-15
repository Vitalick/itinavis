include!("../register.rs");
#[path = "../../../sdk/native/document.rs"]
pub mod document;
#[path = "../../../sdk/native/document/provider.rs"]
mod provider;
use provider::Document;
#[path = "../../../sdk/native/document/source.rs"]
mod source;
use source::Source;

use document::{MAX_BYTES, MAX_DEPTH, MAX_LINKS, Row, Style};
use pulldown_cmark::{CodeBlockKind, Event as MdEvent, Options, Parser as MdParser, Tag, TagEnd};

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
    if !row.text.is_empty() || !row.links.is_empty() {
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
    let mut cells = 0usize;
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
            MdEvent::Start(Tag::Table(_)) => continue,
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
                cells = 0;
                row.style = Style::Table;
            }
            MdEvent::Start(Tag::TableCell) => {
                if cells > 0 {
                    row.text.push_str("   │   ");
                }
                cells += 1;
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
            MdEvent::Text(s) | MdEvent::Code(s) | MdEvent::Html(s) | MdEvent::InlineHtml(s) => {
                row.text.push_str(&s)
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
