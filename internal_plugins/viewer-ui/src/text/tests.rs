use super::{Content, Format, Mode, Previous, Syntax, TextPreview, prepare};
use itinavis_viewer::{PREVIEW_LIMIT, Token, TokenKind};
use std::path::Path;

#[test]
fn svg_draft_uses_the_unsaved_xml_and_retains_it_for_source_view() {
    let original = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 42 21">
        <rect width="42" height="21" fill="blue"/></svg>"#;
    let Content::Picture(picture) =
        super::draft(Path::new("not-on-disk.svg"), original.into(), None)
    else {
        panic!("missing vector draft");
    };
    assert_eq!((picture.width, picture.height), (42, 21));
    assert_eq!(picture.xml.as_deref(), Some(original));
    assert_eq!(&picture.image.as_bytes(0).unwrap()[..4], &[255, 0, 0, 255]);
}

#[test]
fn truncated_web_assets_keep_map_access_without_formatting_partial_code() {
    for (name, language) in [("bundle.min.js", "javascript"), ("app.min.css", "css")] {
        let mut content = Content::Ready {
            format: Format::Text,
            body: "/* partial".into(),
            truncated: true,
            fallback: false,
            document: None,
        };
        prepare(
            &mut content,
            Path::new(name),
            Some(itinavis_viewer::document::Kind::Web),
            None,
        );
        let Content::Ready {
            document: Some(Ok(doc)),
            ..
        } = content
        else {
            panic!("missing map controls");
        };
        let web = doc.web.unwrap();
        assert_eq!(web.language, language);
        assert!(web.formatted.is_err());
    }
}

#[test]
fn read_more_only_retains_sdk_blocks_attached_to_the_same_source_prefix() {
    for (body, keep) in [("heading\nmore", true), ("changed\nmore", false)] {
        let mut initial = Content::Ready {
            format: Format::Text,
            body: "heading\n".into(),
            truncated: true,
            fallback: false,
            document: Some(Ok(super::Document {
                title: "Plugin".into(),
                prefix_blocks: true,
                ..Default::default()
            })),
        };
        let mut next = Content::Ready {
            format: Format::Text,
            body: body.into(),
            truncated: false,
            fallback: false,
            document: None,
        };
        prepare(
            &mut next,
            Path::new("x.flow"),
            None,
            Previous::capture(&mut initial),
        );
        assert_eq!(
            matches!(next,Content::Ready{document:Some(Ok(d)), ..} if d.title == "Plugin"),
            keep
        );
    }
}

#[test]
fn read_more_preserves_explicit_choices_and_prefix_highlights() {
    let mut state = TextPreview::new(Mode::Both);
    state.highlight_off = true;
    state.outline_changed = true;
    state.show_outline = true;
    state.source_top = 24;
    let next = state.reload();
    assert_eq!(next.mode, Mode::Both);
    assert!(next.highlight_off && next.show_outline && next.outline_changed);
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
        let mut initial = Content::Ready {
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
            Previous::capture(&mut initial),
        );
        assert!(
            matches!(next, Content::Ready {format: Format::Syntax(current),..} if current == syntax)
        );
        if matches!(syntax, Syntax::Tokens { .. }) {
            assert!(
                Previous::capture(&mut initial)
                    .unwrap()
                    .restore("changed", &mut None)
                    .is_none()
            );
        }
    }
}
