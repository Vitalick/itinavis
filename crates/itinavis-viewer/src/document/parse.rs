use super::*;
use pulldown_cmark::{CodeBlockKind, Event as MdEvent, Options, Parser as MdParser, Tag, TagEnd};
use serde::de::{Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::ops::Range;
use toml_edit::{ImDocument, Item, TableLike, Value};
use yaml_rust::parser::{Event, Parser};

pub(super) fn build(doc: &mut Document, kind: Kind, src: &str) -> Result<(), String> {
    let source = Source {
        text: src,
        breaks: src.match_indices('\n').map(|(i, _)| i).collect(),
    };
    let root = Row {
        line: 1,
        path: "$".into(),
        ..Row::default()
    };
    match kind {
        Kind::Markdown => markdown(doc, &source),
        Kind::Yaml => yaml(doc, src),
        Kind::Json => {
            let raw = serde_json::from_str::<&RawValue>(src).map_err(|e| e.to_string())?;
            json(doc, &source, root, raw, None)
        }
        Kind::Toml => {
            let data = ImDocument::parse(src).map_err(|e| {
                let line = e.span().map_or(1, |s| source.line(s.start));
                format!("{line} · {}", e.message())
            })?;
            table(doc, &source, root, data.as_table())
        }
    }
}

// Parser offsets are byte positions. Pre-index the line breaks once for all formats.
struct Source<'a> {
    text: &'a str,
    breaks: Vec<usize>,
}
impl Source<'_> {
    fn line(&self, byte: usize) -> usize {
        self.breaks.partition_point(|&b| b < byte) + 1
    }

    fn locate(&self, row: &mut Row, span: Range<usize>) {
        row.line = self.line(span.start);
        let last = self.line(span.end.saturating_sub(1));
        row.end_line = (last > row.line).then_some(last);
    }

    // &RawValue borrows its complete token directly from the input, including quotes.
    fn json_span(&self, raw: &RawValue) -> Range<usize> {
        let start = raw.get().as_ptr().addr() - self.text.as_ptr().addr();
        start..start + raw.get().len()
    }
}

fn child_path(parent: &str, key: &str) -> String {
    if !key.is_empty() && key.chars().all(|c| c.is_alphanumeric() || c == '_') {
        format!("{parent}.{key}")
    } else {
        format!("{parent}[{}]", serde_json::Value::String(key.to_owned()))
    }
}

fn key_row(parent: &Row, key: &str) -> Row {
    Row {
        title: key.to_owned(),
        depth: parent.depth + 1,
        path: child_path(&parent.path, key),
        line: parent.line,
        ..Row::default()
    }
}

fn index_row(parent: &Row, index: usize) -> Row {
    Row {
        title: format!("[{index}]"),
        depth: parent.depth + 1,
        path: format!("{}[{index}]", parent.path),
        line: parent.line,
        ..Row::default()
    }
}

fn group(doc: &mut Document, mut row: Row, len: usize, array: bool) -> Result<usize, String> {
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

struct Container {
    index: usize,
    map: bool,
    key: Option<(String, usize)>,
}

fn yaml(doc: &mut Document, src: &str) -> Result<(), String> {
    // Read parser events rather than expanding aliases, including recursive references.
    let mut parser = Parser::new(src.chars());
    let mut stack = Vec::<Container>::new();
    let mut number = 0;
    loop {
        let (ev, mark) = parser.next().map_err(|e| e.to_string())?;
        let mut line = mark.line();
        match ev {
            Event::StreamEnd => break,
            Event::DocumentStart => {
                number += 1;
                continue;
            }
            Event::MappingEnd | Event::SequenceEnd => {
                if let Some(container) = stack.pop() {
                    let r = &mut doc.rows[container.index];
                    r.text = if container.map {
                        format!("{{{}}}", r.children)
                    } else {
                        format!("[{}]", r.children)
                    };
                }
                continue;
            }
            Event::StreamStart | Event::Nothing | Event::DocumentEnd => continue,
            _ => {}
        }
        let (title, path) = if let Some(c) = stack.last_mut() {
            let parent = &mut doc.rows[c.index];
            let pair = if c.map {
                let Some((key, key_line)) = c.key.take() else {
                    if let Event::Scalar(key, ..) = ev {
                        c.key = Some((key, line));
                        continue;
                    }
                    return Err(format!("{line} · YAML key"));
                };
                line = key_line;
                let path = child_path(&parent.path, &key);
                (key, path)
            } else {
                let index = parent.children;
                (format!("[{index}]"), format!("{}[{index}]", parent.path))
            };
            parent.children += 1;
            pair
        } else {
            (format!("--- {number}"), format!("$[{}]", number - 1))
        };
        let mut row = Row {
            title,
            path,
            line,
            depth: stack.len(),
            ..Row::default()
        };
        match ev {
            Event::MappingStart(_) | Event::SequenceStart(_) => {
                row.style = Style::Group;
                let index = doc.push(row)?;
                stack.push(Container {
                    index,
                    map: matches!(ev, Event::MappingStart(_)),
                    key: None,
                });
            }
            Event::Scalar(value, ..) => {
                row.text = value;
                doc.push(row)?;
            }
            Event::Alias(i) => {
                row.text = format!("*{i}");
                doc.push(row)?;
            }
            _ => {}
        }
    }
    Ok(())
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
                    && row.links.len() < 32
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
