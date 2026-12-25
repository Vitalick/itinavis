//! SecureCRT Command Manager exports SEND records, separate from login
//! scripts, key mappings and button bars. Only the name and text are data.
use super::{Node, rules, wire};
use std::{collections::BTreeSet, iter::Peekable, str::Chars};

pub(super) fn read(root: Node<'_, '_>) -> Option<wire::Commands> {
    let mut entries = BTreeSet::new();
    let mut skipped = 0;
    for folder in root
        .children()
        .filter(|n| n.has_tag_name("key") && n.attribute("name") == Some("Commands"))
    {
        for commands in folder
            .descendants()
            .filter(|n| n.has_tag_name("key") && n.attribute("name") == Some("__Commands__"))
        {
            let mut parents = Vec::new();
            for parent in commands.ancestors().skip(1).take_while(|p| *p != folder) {
                if !parent.has_tag_name("key") || parents.len() >= 32 {
                    parents.push("");
                    break;
                }
                parents.push(parent.attribute("name").unwrap_or("").trim());
            }
            parents.reverse();
            for group in commands.children().filter(|n| n.has_tag_name("array")) {
                let name = group.attribute("name").unwrap_or("").trim();
                let parts = parents.iter().copied().chain([name]);
                let valid = parts.clone().map(|s| s.len() + 1).sum::<usize>() <= 256
                    && parts.clone().all(component);
                let prefix = if valid {
                    parts.collect::<Vec<_>>().join("/")
                } else {
                    String::new()
                };
                for item in group.children().filter(|n| n.has_tag_name("string")) {
                    let Some(entry) = item
                        .text()
                        .filter(|_| valid)
                        .and_then(|row| command(&prefix, row))
                    else {
                        skipped += 1;
                        continue;
                    };
                    if entries.len() < rules::MAX_COMMANDS {
                        entries.insert(entry);
                    } else if !entries.contains(&entry) {
                        skipped += 1;
                    }
                }
            }
        }
    }
    (!entries.is_empty() || skipped > 0).then(|| wire::Commands {
        entries: entries.into_iter().collect(),
        skipped,
    })
}

fn component(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(['\\', '/', ':'])
        && !name.contains(char::is_control)
}

// Commas and backslashes can be escaped in the record itself. Decode this
// layer before interpreting SEND's escaped line breaks and tabs.
fn field(chars: &mut Peekable<Chars<'_>>) -> Option<String> {
    let quoted = chars.next_if_eq(&'"').is_some();
    let mut value = String::new();
    while let Some(c) = chars.next() {
        match c {
            ',' if !quoted => return Some(value),
            '"' if quoted => {
                if chars.next_if_eq(&'"').is_some() {
                    value.push('"');
                } else {
                    return chars.next_if_eq(&',').map(|_| value);
                }
            }
            '\\' if matches!(chars.peek(), Some(',' | '\\')) => value.push(chars.next()?),
            _ => value.push(c),
        }
    }
    None
}

fn command(prefix: &str, row: &str) -> Option<(String, String)> {
    let mut fields = row.strip_prefix("SEND,")?.chars().peekable();
    let text = field(&mut fields)?;
    let label = field(&mut fields)?;
    let label = label.trim();
    if !component(label) || prefix.len() + 1 + label.len() > 256 {
        return None;
    }
    let mut chars = text.chars().peekable();
    let mut body = String::new();
    while let Some(c) = chars.next() {
        let c = match c {
            '\\' if chars.next_if_eq(&'n').is_some() => '\n',
            '\\' if chars.next_if_eq(&'r').is_some() => '\r',
            '\\' if chars.next_if_eq(&'t').is_some() => '\t',
            '\\' if chars.next_if_eq(&'\\').is_some() => '\\',
            c => c,
        };
        if c.is_control() && !matches!(c, '\r' | '\n' | '\t') {
            return None;
        }
        body.push(c);
    }
    if body.trim().is_empty() || body.len() > 65536 {
        return None;
    }
    Some((
        format!("{prefix}/{label}"),
        body.replace("\r\n", "\n").replace('\r', "\n"),
    ))
}
