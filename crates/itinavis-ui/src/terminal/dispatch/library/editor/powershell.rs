//! The bundled syntect grammars lack PowerShell. Use the same theme tokens
//! on an editor decoration layer, leaving the built-in highlighter intact.
use gpui_kit::{
    App,
    base::input::{HighlightStyleResolver, TextDecoration},
    component::ActiveTheme,
};
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

fn tokens(text: &str) -> impl Iterator<Item = (Range<usize>, &'static str)> + '_ {
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?ix)
            (?P<comment> <\# (?s:.*?) (?:\#>|\z) | \# [^\r\n]* )
          | (?P<string> '(?:''|[^'])*' | " (?: \x60. | [^"\x60] )* " )
          | (?P<constant> \$ (?:true|false|null) \b )
          | (?P<variable> \$ (?: \{ [^}\r\n]+ \} | [\w:?]+ ) )
          | (?P<function> \b [a-z]+ - [\w-]+ )
          | (?P<keyword> \b (?: if|else|elseif|foreach|in|switch|while|for|do|until|
                break|continue|return|function|filter|begin|process|end|param|class|
                try|catch|finally|throw|exit ) \b )
          | (?P<property> - [a-z] [\w-]* )
          | (?P<number> \b \d+ (?:\.\d+)? \b )
        "#,
        )
        .unwrap()
    });
    TOKENS.captures_iter(text).filter_map(|capture| {
        TOKENS
            .capture_names()
            .flatten()
            .find_map(|name| capture.name(name).map(|token| (token.range(), name)))
    })
}

pub(super) fn highlights(text: &str, cx: &App) -> Vec<TextDecoration> {
    let theme = &cx.theme().highlight_theme;
    tokens(text)
        .filter_map(|(range, name)| Some(TextDecoration::new(range, theme.style(name)?)))
        .collect()
}

#[test]
fn powershell_comments_quotes_and_utf8_variables_have_distinct_styles() {
    let text = "if ($имя) { Get-Item -Path 'C:/#one' } # $ignored\n<# block\ncomment #>";
    let spans: Vec<_> = tokens(text)
        .map(|(range, name)| (&text[range], name))
        .collect();
    assert_eq!(
        spans,
        [
            ("if", "keyword"),
            ("$имя", "variable"),
            ("Get-Item", "function"),
            ("-Path", "property"),
            ("'C:/#one'", "string"),
            ("# $ignored", "comment"),
            ("<# block\ncomment #>", "comment")
        ]
    );
}

#[gpui_kit::test]
fn powershell_gets_colors_from_the_editor_theme(cx: &mut gpui_kit::TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        let styles = highlights("Get-Item -Path '$HOME' # test", cx);
        assert!(styles.iter().any(|token| token.style.color.is_some()));
    });
}
