//! Syntax metadata refers to the source held by the host. A helper can name
//! a built-in language or supply semantic roles, never replace the source.
use super::{LIMIT, OUTPUT_LIMIT, language, request_for, validate};
use std::{
    io::{self, Write},
    ops::Range,
};

pub const SYNTAX_VERSION: &str = "itinavis-viewer-v3";
pub const TOKEN_LIMIT: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Syntax {
    /// A token recognized by [language].
    Language(String),
    /// A short label and ordered, non-overlapping ranges in the original text.
    Tokens { title: String, tokens: Vec<Token> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// Half-open UTF-8 byte offsets into the string supplied to [run_syntax].
    pub range: Range<usize>,
    pub kind: TokenKind,
}

/// Semantic roles resolved by the active editor theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Attribute,
    Boolean,
    Comment,
    Constant,
    Function,
    Keyword,
    Number,
    Operator,
    Property,
    Punctuation,
    String,
    Type,
    Variable,
}

impl TokenKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Attribute => "attribute",
            Self::Boolean => "boolean",
            Self::Comment => "comment",
            Self::Constant => "constant",
            Self::Function => "function",
            Self::Keyword => "keyword",
            Self::Number => "number",
            Self::Operator => "operator",
            Self::Property => "property",
            Self::Punctuation => "punctuation",
            Self::String => "string",
            Self::Type => "type",
            Self::Variable => "variable",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "attribute" => Self::Attribute,
            "boolean" => Self::Boolean,
            "comment" => Self::Comment,
            "constant" => Self::Constant,
            "function" => Self::Function,
            "keyword" => Self::Keyword,
            "number" => Self::Number,
            "operator" => Self::Operator,
            "property" => Self::Property,
            "punctuation" => Self::Punctuation,
            "string" => Self::String,
            "type" => Self::Type,
            "variable" => Self::Variable,
            _ => return None,
        })
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn source(prefix: &[u8], truncated: bool) -> io::Result<&str> {
    if prefix.len() > LIMIT {
        return Err(invalid());
    }
    let text = match std::str::from_utf8(prefix) {
        Ok(text) => text,
        Err(e) if truncated && e.error_len().is_none() => {
            std::str::from_utf8(&prefix[..e.valid_up_to()]).map_err(|_| invalid())?
        }
        Err(_) => return Err(invalid()),
    };
    validate("source", text)?;
    Ok(text.trim_start_matches('\u{feff}'))
}

/// Highlight a UTF-8 source prefix. The handler gets text without the initial
/// BOM, with original line endings and without a cut final UTF-8 character.
/// Only validated metadata is written to stdout.
pub fn run_syntax(handler: impl FnOnce(&str, bool) -> io::Result<Syntax>) -> io::Result<()> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let (prefix, truncated) = request_for(&args, SYNTAX_VERSION)?;
    let syntax = handler(source(&prefix, truncated)?, truncated)?;
    let output = encode(syntax)?;
    decode_syntax(&output, &prefix, truncated)?;
    io::stdout().lock().write_all(&output)
}

fn encode(syntax: Syntax) -> io::Result<Vec<u8>> {
    let mut output = format!("{SYNTAX_VERSION}\n").into_bytes();
    match syntax {
        Syntax::Language(id) => {
            let (id, _) = language(&id).ok_or_else(invalid)?;
            writeln!(output, "language\t{id}")?;
        }
        Syntax::Tokens { title, tokens } => {
            valid_title(&title)?;
            if tokens.len() > TOKEN_LIMIT {
                return Err(invalid());
            }
            writeln!(output, "tokens\t{title}")?;
            for Token { kind, range } in tokens {
                writeln!(output, "{}\t{}\t{}", kind.name(), range.start, range.end)?;
            }
        }
    }
    Ok(output)
}

fn valid_title(title: &str) -> io::Result<()> {
    if title.len() > 64 || title.trim().is_empty() || title.chars().any(char::is_control) {
        return Err(invalid());
    }
    Ok(())
}

/// Check a v3 response against the **same prefix and truncation flag** that
/// were supplied to the helper. Returns the original text and presentation
/// metadata. Rejects malformed, unordered, overlapping or out-of-range tokens.
pub fn decode_syntax<'a>(
    output: &[u8],
    prefix: &'a [u8],
    truncated: bool,
) -> io::Result<(&'a str, Syntax)> {
    if output.len() > OUTPUT_LIMIT {
        return Err(invalid());
    }
    let text = source(prefix, truncated)?;
    let mut lines = std::str::from_utf8(output).map_err(|_| invalid())?.lines();
    if lines.next() != Some(SYNTAX_VERSION) {
        return Err(invalid());
    }
    let header = lines.next().and_then(|line| line.split_once('\t'));
    let syntax = match header {
        Some(("language", id)) if lines.next().is_none() => {
            Syntax::Language(language(id).ok_or_else(invalid)?.0.into())
        }
        Some(("tokens", title)) => {
            valid_title(title)?;
            let mut tokens = Vec::new();
            let mut last = 0;
            for line in lines {
                if tokens.len() >= TOKEN_LIMIT {
                    return Err(invalid());
                }
                let mut fields = line.splitn(3, '\t');
                let kind = fields
                    .next()
                    .and_then(TokenKind::from_name)
                    .ok_or_else(invalid)?;
                let mut offset = || {
                    fields
                        .next()
                        .and_then(|s| s.parse::<usize>().ok())
                        .ok_or_else(invalid)
                };
                let start = offset()?;
                let end = offset()?;
                if start < last || start >= end || text.get(start..end).is_none() {
                    return Err(invalid());
                }
                tokens.push(Token {
                    kind,
                    range: start..end,
                });
                last = end;
            }
            Syntax::Tokens {
                title: title.into(),
                tokens,
            }
        }
        _ => return Err(invalid()),
    };
    Ok((text, syntax))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    #[test]
    fn uses_exact_host_text_and_preserves_utf8_byte_offsets() {
        let input = "\u{feff}я\r\n42λ".as_bytes();
        let prefix = &input[..input.len() - 1];
        let syntax = Syntax::Tokens {
            title: "Test".into(),
            tokens: vec![
                Token {
                    kind: TokenKind::Keyword,
                    range: 0..2,
                },
                Token {
                    kind: TokenKind::Number,
                    range: 4..6,
                },
            ],
        };
        let output = encode(syntax.clone()).unwrap();
        assert_eq!(
            decode_syntax(&output, prefix, true).unwrap(),
            ("я\r\n42", syntax)
        );
        assert!(decode_syntax(&output, prefix, false).is_err());
        let output = encode(Syntax::Language("Python".into())).unwrap();
        assert_eq!(
            decode_syntax(&output, b"source", false).unwrap(),
            ("source", Syntax::Language("python".into()))
        );
        assert!(decode_syntax(&output, b"bin\0", true).is_err());
        assert!(decode_syntax(&output, &[b'a'; LIMIT + 1], false).is_err());
    }

    #[test]
    fn rejects_untrusted_metadata_and_invalid_ranges() {
        for tail in [
            "language\tunknown",
            "language\tpython\nbody",
            "tokens\t\t",
            "tokens\t\nkeyword\t0\t2",
            "tokens\tname\nhtml\t0\t2",
            "tokens\tname\nnumber\t0\t1",
            "tokens\tname\nnumber\t2\t4",
            "tokens\tname\nnumber\t0\t0",
            "tokens\tname\nkeyword\t0\t2\nkeyword\t0\t3",
            "tokens\tname\nkeyword\t2\t3\nkeyword\t0\t2",
        ] {
            let output = format!("{SYNTAX_VERSION}\n{tail}");
            assert!(
                decode_syntax(output.as_bytes(), "я2".as_bytes(), false).is_err(),
                "{tail}"
            );
        }
        let mut output = format!("{SYNTAX_VERSION}\ntokens\tTest\n");
        for i in 0..=TOKEN_LIMIT {
            writeln!(&mut output, "number\t{i}\t{}", i + 1).unwrap();
        }
        assert!(decode_syntax(output.as_bytes(), &[b'1'; LIMIT], false).is_err());
        assert!(decode_syntax(&[0; OUTPUT_LIMIT + 1], b"", false).is_err());
    }
}
