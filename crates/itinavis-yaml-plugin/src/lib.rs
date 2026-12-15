include!("../../../plugins/modules/yaml.rs");
#[path = "../../../sdk/native/document.rs"]
pub mod document;
#[path = "../../../sdk/native/document/provider.rs"]
mod provider;
use provider::Document;
#[path = "../../../sdk/native/document/tree.rs"]
pub mod tree;

use document::{Row, Style};
use tree::child_path;
use yaml_rust::parser::{Event, Parser};

struct Container {
    index: usize,
    map: bool,
    key: Option<(String, usize)>,
}

fn build(doc: &mut Document, src: &str) -> Result<(), String> {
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
