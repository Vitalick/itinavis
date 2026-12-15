//! This test is also a standalone v3 helper. No shell, preinstalled plugins
//! or access to the user's plugin directory are needed for the round trip.
use itinavis_viewer::{Format, PREVIEW_LIMIT, Syntax, Token, TokenKind, ViewerPlugin};
use itinavis_viewer_sdk::{SYNTAX_VERSION, run_syntax};
use std::{env, io, path::Path};

fn main() -> io::Result<()> {
    if env::args().nth(1).as_deref() == Some(SYNTAX_VERSION) {
        return run_syntax(|source, truncated| {
            assert!(env::args().nth(2).unwrap().ends_with(".flow"));
            if truncated {
                assert_eq!(source.len(), PREVIEW_LIMIT);
                return Ok(Syntax::Language("python".into()));
            }
            Ok(Syntax::Tokens {
                title: "Flow".into(),
                tokens: vec![Token {
                    range: 0..4,
                    kind: TokenKind::Keyword,
                }],
            })
        });
    }

    let rule = format!("flow={SYNTAX_VERSION}|{}", env::current_exe()?.display());
    let plugin = ViewerPlugin::resolve(Path::new("remote/sample.flow"), &rule)?.unwrap();
    let source = "step начало\r\n";
    let preview = plugin.preview(source.as_bytes())?;
    assert_eq!(preview.body, source);
    assert!(!preview.truncated);
    let Format::Syntax(Syntax::Tokens { title, tokens }) = preview.format else {
        panic!("expected custom highlighting");
    };
    assert_eq!(title, "Flow");
    assert_eq!(tokens.len(), 1);
    assert_eq!(&preview.body[tokens[0].range.clone()], "step");
    assert_eq!(tokens[0].kind, TokenKind::Keyword);

    let preview = plugin.preview(&[b'x'; PREVIEW_LIMIT + 1][..])?;
    assert!(preview.truncated);
    assert_eq!(preview.body.len(), PREVIEW_LIMIT);
    assert_eq!(
        preview.format,
        Format::Syntax(Syntax::Language("python".into()))
    );
    assert!(plugin.preview(&b"abc"[..]).is_err()); // token exceeds the prefix
    Ok(())
}
