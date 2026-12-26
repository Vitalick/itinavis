use super::{Content, Format, Mode, Previous, Syntax, TextPreview, prepare};
use itinavis_viewer::{PREVIEW_LIMIT, Token, TokenKind};
use std::path::Path;

#[gpui_kit::test]
async fn read_only_text_accepts_menu_and_platform_find(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::{
        AppContext, Focusable, KeyBinding, NoAction, OperatingSystem, PlatformInfo,
        test::TestWindowExt,
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, |_, cx| {
                cx.new(|_| crate::PreviewPane::new(Default::default()))
            })
        })
        .await
        .unwrap();
    let host = cx.update(|cx| cx.platform_info());
    // GPUI compiles Ctrl+F as MoveRight on Mac. Changing PlatformInfo alone
    // leaves that binding ahead of the viewer's Windows and Linux key handler.
    if host.is_mac() {
        cx.update(|cx| cx.bind_keys([KeyBinding::new("ctrl-f", NoAction, Some("Input"))]));
    }
    for (os, shortcut) in [
        (OperatingSystem::Windows, "ctrl-f"),
        (OperatingSystem::Linux, "ctrl-f"),
        (OperatingSystem::Mac, "cmd-f"),
    ] {
        cx.set_platform_info(PlatformInfo { os, ..host });
        pane.update(cx, |p, cx| {
            p.discard(cx);
            p.content = Content::Ready {
                format: Format::Text,
                body: "one two one".into(),
                truncated: false,
                fallback: false,
                document: None,
            };
            cx.notify();
        });
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let editor = pane.read(cx).text.editor.clone().unwrap();
            win.focus(&editor.focus_handle(cx), cx);
            win.render_frame(cx);
            win.press(shortcut, cx);
            win.render_frame(cx);
            assert!(
                pane.read(cx).find_open(),
                "{shortcut} did not open search on {os:?}"
            );
            assert!(win.find("search-query").visible());
            win.click("search-regex", cx);
            win.click("search-query", cx);
            win.input("[", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("search-error").visible());
            win.press("backspace", cx);
            win.input("o.e", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("search-count").label(), Some("1/2"));
            win.press("shift-f3", cx);
            win.render_frame(cx);
            assert_eq!(win.find("search-count").label(), Some("2/2"));
            win.press("f3", cx);
            win.render_frame(cx);
            assert_eq!(win.find("search-count").label(), Some("1/2"));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            let editor = pane.read(cx).text.editor.clone().unwrap();
            assert!(!pane.read(cx).find_open());
            pane.update(cx, |p, cx| p.find_text(win, cx));
            assert!(pane.read(cx).find_open());
            assert_eq!(editor.read(cx).value().as_str(), "one two one");
        })
        .unwrap();
    }
}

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
