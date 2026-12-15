//! Semantic styles shared by SSH grammars and viewer extensions.
use gpui_kit::{
    Context, HighlightStyle, SharedString, Window,
    base::input::{
        EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter,
        InputHighlighterFactory, Rope,
    },
};
use std::{ops::Range, rc::Rc};

pub(super) type Spans = Vec<(Range<usize>, &'static str)>;

struct Semantic {
    language: SharedString,
    spans: Rc<Spans>,
}

pub(super) fn factory(id: &'static str, spans: Spans) -> InputHighlighterFactory {
    let spans = Rc::new(spans);
    Rc::new(move |language| {
        (language == id).then(|| {
            Box::new(Semantic {
                language: id.into(),
                spans: spans.clone(),
            }) as Box<dyn InputHighlighter>
        })
    })
}

impl InputHighlighter for Semantic {
    fn language(&self) -> SharedString {
        self.language.clone()
    }

    fn update(
        &mut self,
        edit: Option<InputEdit>,
        text: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut Context<EditorState>,
    ) {
        // SSH grammars can regenerate offsets on edits. External providers
        // are not run on keystrokes, so invalidate their old token ranges.
        if edit.is_some() {
            self.spans = match self.language.as_ref() {
                "ssh_config" | "ssh_keys" => Rc::new(super::ssh::parse(
                    &text.to_string(),
                    self.language.as_ref() == "ssh_keys",
                )),
                _ => Rc::default(),
            };
        }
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
