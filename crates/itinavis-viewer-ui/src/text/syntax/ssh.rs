//! SSH files have no grammar in the bundled syntax set. Treat each directive
//! or key line independently, keeping only byte offsets and semantic names.
use gpui_kit::{
    Context, HighlightStyle, SharedString, Window,
    base::input::{
        EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, Rope,
    },
};
use std::ops::Range;

type Spans = Vec<(Range<usize>, &'static str)>;

struct Ssh {
    language: SharedString,
    spans: Spans,
}

pub(super) fn create(language: &str) -> Option<Box<dyn InputHighlighter>> {
    matches!(language, "ssh_config" | "ssh_keys").then(|| {
        Box::new(Ssh {
            language: language.to_owned().into(),
            spans: Vec::new(),
        }) as Box<dyn InputHighlighter>
    })
}

pub(super) fn key_type(word: &str) -> bool {
    matches!(word, "ssh-rsa" | "ssh-dss" | "ssh-ed25519")
        || word.starts_with("ecdsa-sha2-")
        || word.starts_with("sk-ssh-")
        || word.starts_with("sk-ecdsa-")
        || word.ends_with("-cert-v01@openssh.com")
}

impl InputHighlighter for Ssh {
    fn language(&self) -> SharedString {
        self.language.clone()
    }

    fn update(
        &mut self,
        _: Option<InputEdit>,
        text: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut Context<EditorState>,
    ) {
        self.spans = parse(&text.to_string(), self.language == "ssh_keys");
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let start = self
            .spans
            .partition_point(|(span, _)| span.end <= range.start);
        let mut runs = Vec::new();
        let mut at = range.start;
        for (span, name) in &self.spans[start..] {
            if span.start >= range.end {
                break;
            }
            if at < span.start {
                runs.push((at..span.start, HighlightStyle::default()));
            }
            let end = span.end.min(range.end);
            runs.push((
                span.start.max(at)..end,
                resolver.style(name).unwrap_or_default(),
            ));
            at = end;
        }
        if at < range.end {
            runs.push((at..range.end, HighlightStyle::default()));
        }
        runs
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

fn parse(text: &str, keys: bool) -> Spans {
    let mut spans = Vec::new();
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim();
        let base = offset + raw.len() - raw.trim_start().len();
        offset += raw.len();
        if line.is_empty() {
            continue;
        }
        let mut paint = |range: Range<usize>, name| {
            if !range.is_empty() {
                spans.push((base + range.start..base + range.end, name));
            }
        };
        if line.starts_with('#') {
            paint(0..line.len(), "comment");
        } else if keys {
            if line.starts_with("-----") {
                paint(0..line.len(), "keyword");
            } else if let Some(kind) = line.split_ascii_whitespace().find(|word| key_type(word)) {
                let start = line.find(kind).unwrap_or_default();
                paint(0..start, "attribute");
                paint(start..start + kind.len(), "keyword");
                let field = line[start + kind.len()..].trim_start();
                let data = line.len() - field.len();
                let end = data + field.find(char::is_whitespace).unwrap_or(field.len());
                paint(data..end, "string");
                paint(end..line.len(), "comment");
            } else if let Some((key, _)) = line.split_once(": ") {
                paint(0..key.len(), "keyword");
                paint(key.len() + 2..line.len(), "string");
            } else {
                paint(0..line.len(), "string");
            }
        } else {
            let code = before_comment(line);
            let end = code
                .find(|c: char| c == '=' || c.is_whitespace())
                .unwrap_or(code.len());
            paint(0..end, "keyword");
            let value = code[end..].trim_start_matches(|c: char| c == '=' || c.is_whitespace());
            let name = if value.bytes().all(|b| b.is_ascii_digit()) {
                "number"
            } else if value.eq_ignore_ascii_case("yes") || value.eq_ignore_ascii_case("no") {
                "boolean"
            } else if code[..end].eq_ignore_ascii_case("host")
                || code[..end].eq_ignore_ascii_case("match")
            {
                "function"
            } else {
                "string"
            };
            paint(code.len() - value.len()..code.len(), name);
            paint(code.len()..line.len(), "comment");
        }
    }
    spans
}

fn before_comment(line: &str) -> &str {
    let mut quoted = false;
    let mut escaped = false;
    let mut space = false;
    for (index, ch) in line.char_indices() {
        if escaped {
            escaped = false;
        } else {
            match ch {
                '\\' => escaped = true,
                '"' => quoted = !quoted,
                '#' if space && !quoted => return line[..index].trim_end(),
                _ => {}
            }
        }
        space = ch.is_whitespace();
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::highlighter::HighlightTheme;

    #[test]
    fn config_directives_quotes_and_keys_have_distinct_theme_styles() {
        let sample = "Host demo\r\n  Port=22\n  IdentityFile \"путь #1\" # note\n";
        let spans = parse(sample, false);
        assert!(
            spans
                .iter()
                .any(|(span, name)| *name == "string" && &sample[span.clone()] == "\"путь #1\"")
        );
        assert!(
            spans
                .iter()
                .any(|(span, name)| *name == "number" && &sample[span.clone()] == "22")
        );
        let keys = "test ssh-ed25519 AAAA demo\n";
        let names = parse(keys, true);
        assert_eq!(
            names.iter().map(|(_, name)| *name).collect::<Vec<_>>(),
            ["attribute", "keyword", "string", "comment"]
        );
        assert_eq!(&keys[names[2].0.clone()], "AAAA");
        let parser = Ssh {
            language: "ssh_config".into(),
            spans,
        };
        for theme in [
            HighlightTheme::default_light(),
            HighlightTheme::default_dark(),
        ] {
            let styles = parser.styles(&(1..sample.len()), theme.as_ref());
            assert!(styles.windows(2).all(|s| s[0].0.end == s[1].0.start));
            assert_eq!(styles.last().unwrap().0.end, sample.len());
            let color = |token: &str| {
                let position = sample.find(token).unwrap();
                styles
                    .iter()
                    .find(|(span, _)| span.contains(&position))
                    .unwrap()
                    .1
                    .color
            };
            assert!(color("Port").is_some());
            assert_ne!(color("IdentityFile"), color("путь"));
            assert_ne!(color("#1"), color("# note"));
        }
    }
}
