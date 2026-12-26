//! Classify source bytes independently of the current colors and visible lines.
use std::{ops::Range, sync::LazyLock};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchRegion {
    Comment,
    String,
}

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);

/// Parse a complete snapshot on a worker, using the editor's syntax collection.
/// Never silently treat an unavailable grammar as source without comments.
pub fn search_regions(language: &str, text: &str) -> Option<Vec<(Range<usize>, SearchRegion)>> {
    use SearchRegion::*;
    if matches!(language, "ssh_keys" | "ssh_config") {
        return Some(
            super::ssh::parse(text, language == "ssh_keys")
                .into_iter()
                .filter_map(|(range, name)| match name {
                    "comment" => Some((range, Comment)),
                    "string" => Some((range, String)),
                    _ => None,
                })
                .collect(),
        );
    }
    let alias = match language {
        "make" => "Makefile",
        "javascript" => "js",
        "typescript" => "ts",
        "powershell" => "ps1",
        "bash" => "sh",
        "csharp" => "cs",
        "markdown" => "md",
        "gitconfig" => "Git Config",
        other => other,
    };
    let syntax = SYNTAXES
        .find_syntax_by_token(language)
        .or_else(|| SYNTAXES.find_syntax_by_token(alias))?;
    let mut parser = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let comment = Scope::new("comment").ok()?;
    let string = Scope::new("string").ok()?;
    let mut spans: Vec<(Range<usize>, SearchRegion)> = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let ops = parser.parse_line(line, &SYNTAXES).ok()?;
        let mut start = 0;
        for (end, op) in ops
            .iter()
            .map(|(i, op)| (*i, Some(op)))
            .chain([(line.len(), None)])
        {
            if end > start
                && let Some(kind) = stack.scopes.iter().rev().find_map(|s| {
                    if comment.is_prefix_of(*s) {
                        Some(Comment)
                    } else if string.is_prefix_of(*s) {
                        Some(String)
                    } else {
                        None
                    }
                })
            {
                match spans.last_mut() {
                    Some((range, last)) if *last == kind && range.end == offset + start => {
                        range.end = offset + end
                    }
                    _ => spans.push((offset + start..offset + end, kind)),
                }
            }
            if let Some(op) = op {
                stack.apply(op).ok()?;
            }
            start = end;
        }
        offset += line.len();
    }
    Some(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multiline_comments_and_quotes_use_the_source_grammar() {
        let text = "/* first\n猫 */ let cat = r#\"// cat\"#; // cat";
        let spans = search_regions("rust", text).unwrap();
        for (needle, kind) in [
            ("猫", SearchRegion::Comment),
            ("// cat\"", SearchRegion::String),
        ] {
            let at = text.find(needle).unwrap();
            assert!(
                spans.iter().any(|(r, k)| *k == kind && r.contains(&at)),
                "{spans:?}"
            );
        }
        assert!(
            spans
                .iter()
                .all(|(r, _)| !r.contains(&text.find("cat").unwrap()))
        );
    }
}
