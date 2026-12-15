//! Demonstrates both syntax responses using only the supplied UTF-8 prefix.
use itinavis_viewer_sdk::{Syntax, TOKEN_LIMIT, Token, TokenKind, run_syntax};

fn highlight(source: &str) -> Syntax {
    if source.lines().next() == Some("# python") {
        return Syntax::Language("python".into());
    }
    let mut tokens = Vec::new();
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let mut rest = line;
        while !rest.trim_start().is_empty() && tokens.len() < TOKEN_LIMIT {
            rest = rest.trim_start();
            let at = start + line.len() - rest.len();
            if rest.starts_with('#') {
                tokens.push(Token {
                    range: at..start + line.trim_end().len(),
                    kind: TokenKind::Comment,
                });
                break;
            }
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let (word, tail) = rest.split_at(end);
            rest = tail;
            let kind = match word {
                "step" | "wait" | "end" => TokenKind::Keyword,
                "true" | "false" => TokenKind::Boolean,
                _ if word.bytes().all(|b| b.is_ascii_digit()) => TokenKind::Number,
                _ => continue,
            };
            tokens.push(Token {
                range: at..at + word.len(),
                kind,
            });
        }
    }
    Syntax::Tokens {
        title: "Flow".into(),
        tokens,
    }
}

fn main() -> std::io::Result<()> {
    run_syntax(|source, _| Ok(highlight(source)))
}

#[test]
fn selects_a_shared_language_or_highlights_the_original_bytes() {
    assert_eq!(
        highlight("# python\r\npass"),
        Syntax::Language("python".into())
    );
    let source = "step раз 23 # note\r\n end\n";
    let Syntax::Tokens { tokens, .. } = highlight(source) else {
        panic!()
    };
    assert_eq!(
        tokens
            .into_iter()
            .map(|t| &source[t.range])
            .collect::<Vec<_>>(),
        ["step", "23", "# note", "end"]
    );
}
