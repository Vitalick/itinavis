//! Interpret only the saved string. Substitutions can contain paths and
//! backslashes and are never parsed as control sequences.
use super::PARAMETER;
use std::time::Duration;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Payload {
    Command(String),
    String(Vec<(Duration, String)>),
}

pub(super) fn parse(
    mut body: &str,
    value: &str,
    clipboard: impl FnOnce() -> Option<String>,
) -> Result<Payload, &'static str> {
    let paste = std::cell::LazyCell::new(clipboard);
    let mut result = Vec::new();
    let mut at = Duration::ZERO;
    let mut size = 0;
    let mut text = String::new();
    while !body.is_empty() {
        let start = text.len();
        if let Some(rest) = body.strip_prefix(PARAMETER) {
            body = rest;
            text.push_str(value);
        } else if let Some(rest) = body.strip_prefix('\\') {
            body = rest;
            let ch = match rest.as_bytes().first() {
                Some(b'r') => '\r',
                Some(b'n') => '\n',
                Some(b'\\') => '\\',
                Some(b't') => '\t',
                Some(b'e') => '\x1b',
                Some(b'b') => '\x08',
                Some(b'p') => {
                    if !text.is_empty() {
                        result.push((at, std::mem::take(&mut text)));
                    }
                    at += Duration::from_secs(1);
                    body = &rest[1..];
                    continue;
                }
                Some(b'v') => {
                    let clip = paste.as_deref().ok_or("snippet.no_clipboard")?;
                    if clip.len() > 65536 - size {
                        return Err("snippet.too_long");
                    }
                    text.push_str(clip);
                    size += clip.len();
                    body = &rest[1..];
                    continue;
                }
                _ => {
                    text.push('\\');
                    size += 1;
                    if size > 65536 {
                        return Err("snippet.too_long");
                    }
                    continue;
                }
            };
            text.push(ch);
            body = &rest[1..];
        } else {
            let ch = body.chars().next().unwrap();
            text.push(ch);
            body = &body[ch.len_utf8()..];
        }
        size += text.len() - start;
        if size > 65536 {
            return Err("snippet.too_long");
        }
    }
    // Delivery skips empty packets but uses the last timestamp to start the
    // next recipient. Preserve a final pause even when no more text follows.
    if !text.is_empty() || !result.is_empty() {
        result.push((at, text));
    }
    if result.is_empty() {
        return Err("snippet.invalid");
    }
    Ok(Payload::String(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn string_controls_pause_and_literal_substitutions() {
        let message = parse(r"\p\r\n\\\t\e\b\p\p{{value}}\v\v\q\", r"\v", || {
            Some(r"x\n{{value}}".into())
        })
        .unwrap();
        assert_eq!(
            message,
            Payload::String(vec![
                (Duration::from_secs(1), "\r\n\\\t\x1b\x08".into()),
                (
                    Duration::from_secs(3),
                    r"\vx\n{{value}}x\n{{value}}\q\".into()
                ),
            ])
        );
        assert_eq!(
            parse(r"\\v", "", || panic!()).unwrap(),
            Payload::String(vec![(Duration::ZERO, r"\v".into())])
        );
        assert!(parse(r"a\v", "", || None).is_err());
        assert!(parse(r"\v\v", "", || Some("я".repeat(20000))).is_err());
        assert!(parse(r"\v\", "", || Some("a".repeat(65536))).is_err());
    }
}
