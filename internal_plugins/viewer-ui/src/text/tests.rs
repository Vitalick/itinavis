use super::{Content, Format, Mode, Previous, State, Syntax, prepare};
use itinavis_viewer::{PREVIEW_LIMIT, Token, TokenKind};
use std::path::Path;

#[test]
fn read_more_preserves_explicit_choices_and_prefix_highlights() {
    let mut state = State::new(Mode::Both);
    state.highlight_off = true;
    state.outline_changed = true;
    state.outline = true;
    state.source_top = 24;
    let next = state.reload();
    assert_eq!(next.mode, Mode::Both);
    assert!(next.highlight_off && next.outline && next.outline_changed);
    assert_eq!(next.source_anchor, Some((24, 0.)));
    let prefix = "a".repeat(PREVIEW_LIMIT);
    for syntax in [
        Syntax::Language("python".into()),
        Syntax::Tokens {
            title: "Flow".into(),
            tokens: vec![Token {
                range: 0..4,
                kind: TokenKind::Keyword,
            }],
        },
    ] {
        let initial = Content::Ready {
            format: Format::Syntax(syntax.clone()),
            body: prefix.clone().into(),
            truncated: true,
            fallback: false,
            document: None,
        };
        let mut next = Content::Ready {
            format: Format::Text,
            body: format!("{prefix}more").into(),
            truncated: false,
            fallback: false,
            document: None,
        };
        prepare(
            &mut next,
            Path::new("x.flow"),
            None,
            Previous::capture(&initial),
        );
        assert!(
            matches!(next, Content::Ready {format: Format::Syntax(current),..} if current == syntax)
        );
        if matches!(syntax, Syntax::Tokens { .. }) {
            assert!(
                Previous::capture(&initial)
                    .unwrap()
                    .restore("changed")
                    .is_none()
            );
        }
    }
}
