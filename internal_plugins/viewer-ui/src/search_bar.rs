//! One retained bar per tab. Matches are UTF-8 byte ranges in a snapshot,
//! independent of the visible selection used to reveal the current hit.
use super::*;
use gpui_kit::component::input::{InputEvent, TextareaState};
use matches::Query;
pub use matches::{Change, Source, Span};
use std::collections::BTreeSet;

mod matches;
mod view;
pub use view::{Boundary, FieldStatus, SearchOption, clear, newline, option_buttons, text_field};

pub enum SearchEvent {
    Results { reveal: bool },
    Replace(Change),
    Close,
}

pub struct SearchBar {
    field: Entity<TextareaState>,
    replacement: Option<Entity<TextareaState>>,
    terminal: bool,
    expanded: bool,
    preserve_case: bool,
    source: Source,
    query: Query,
    hits: Arc<Vec<Span>>,
    excluded: BTreeSet<usize>,
    current: usize,
    error: Option<&'static str>,
    task: Option<Task<()>>,
    preview_task: Option<Task<()>>,
    preview: Option<Change>,
    anchor: usize,
    pending_step: Option<bool>,
}

impl EventEmitter<SearchEvent> for SearchBar {}

impl SearchBar {
    pub fn new(
        source: Source,
        terminal: bool,
        writable: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| {
            TextareaState::new(win, cx)
                .auto_grow(1, 4)
                .placeholder(label("common.find"))
        });
        cx.subscribe(&field, |bar, field, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                bar.query.text = field.read(cx).value();
                bar.refresh(cx);
            }
        })
        .detach();
        let replacement = writable.then(|| {
            let input = cx.new(|cx| {
                TextareaState::new(win, cx)
                    .auto_grow(1, 4)
                    .placeholder(label("editor.search.literal"))
            });
            cx.subscribe(&input, |bar, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    bar.refresh_preview(cx);
                }
            })
            .detach();
            input
        });
        let anchor = if terminal {
            usize::MAX
        } else {
            source.selection.first().map_or(0, |r| r.start)
        };
        Self {
            field,
            replacement,
            terminal,
            expanded: false,
            preserve_case: false,
            source,
            query: Query::default(),
            hits: Arc::default(),
            excluded: BTreeSet::new(),
            current: 0,
            error: None,
            task: None,
            preview_task: None,
            preview: None,
            anchor,
            pending_step: None,
        }
    }

    pub fn open(&mut self, replace: bool, win: &mut Window, cx: &mut Context<Self>) {
        self.expanded = replace && self.replacement.is_some();
        self.refresh_preview(cx);
        let field = self.field.clone();
        field.update(cx, |s, cx| {
            s.focus(win, cx);
            s.select_all(win, cx);
        });
        cx.notify();
    }

    pub fn replacing(&self) -> bool {
        self.expanded
    }

    pub fn decorations(&self, cx: &App) -> Vec<gpui_kit::base::input::RangeDecoration> {
        use gpui_kit::base::input::{RangeDecoration, RangeDecorationStyle};
        let mut hits = Vec::new();
        for hit in self.hits() {
            let current = self.current() == Some(hit);
            let excluded = self.excluded(hit);
            let mark = RangeDecoration::new(hit.clone());
            if !excluded {
                let fill = if current {
                    cx.theme().primary.opacity(0.42)
                } else {
                    cx.theme().warning.opacity(0.32)
                };
                hits.push(
                    mark.clone()
                        .with_color(fill)
                        .with_style(RangeDecorationStyle::Fill),
                );
            }
            if current || excluded {
                hits.push(mark.with_color(if excluded {
                    cx.theme().muted_foreground
                } else {
                    cx.theme().primary
                }));
            }
        }
        hits
    }

    pub fn source(&self) -> &Source {
        &self.source
    }
    pub fn suspend(&mut self) {
        self.task = None;
        self.hits = Arc::default();
        self.source = Source::default();
        self.query.selection_only = false;
        self.pending_step = None;
    }
    pub fn hits(&self) -> &[Span] {
        &self.hits
    }
    pub fn current(&self) -> Option<&Span> {
        self.hits.get(self.current)
    }
    pub fn excluded(&self, hit: &Span) -> bool {
        self.excluded.contains(&hit.start)
    }

    pub fn update_source(&mut self, source: Source, reveal: bool, cx: &mut Context<Self>) {
        if source.language.is_none() {
            self.query.scope = Default::default();
        }
        self.source = source;
        self.excluded.clear();
        self.scan(reveal, cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.pending_step = None;
        self.excluded.clear();
        self.scan(true, cx);
    }

    fn scan(&mut self, reveal: bool, cx: &mut Context<Self>) {
        // Dropping the previous task prevents late results from replacing newer input.
        self.task = None;
        self.preview_task = None;
        self.preview = None;
        self.hits = Arc::default();
        self.error = None;
        self.current = 0;
        cx.emit(SearchEvent::Results { reveal: false });
        cx.notify();
        if self.query.text.is_empty() {
            return;
        }
        let query = self.query.clone();
        let source = self.source.clone();
        let work = cx.background_spawn(async move { query.find(&source) });
        self.task = Some(cx.spawn(async move |owner, cx| {
            let result = work.await;
            let _ = owner.update(cx, |bar, cx| {
                bar.task = None;
                match result {
                    Ok(hits) => {
                        let ix = hits.partition_point(|hit| hit.start < bar.anchor);
                        bar.current = if ix < hits.len() {
                            ix
                        } else if bar.terminal {
                            hits.len().saturating_sub(1)
                        } else {
                            0
                        };
                        bar.hits = Arc::new(hits);
                        if bar.expanded {
                            bar.refresh_preview(cx);
                        }
                        if let Some(previous) = bar.pending_step.take()
                            && !bar.hits.is_empty()
                        {
                            bar.navigate(previous, cx);
                            return;
                        }
                    }
                    Err(key) => bar.error = Some(key),
                }
                cx.emit(SearchEvent::Results { reveal });
                cx.notify();
            });
        }));
    }

    pub fn navigate(&mut self, previous: bool, cx: &mut Context<Self>) {
        let n = self.hits.len();
        if n == 0 {
            if self.task.is_some() {
                self.pending_step = Some(previous);
            }
            return;
        }
        self.current = (self.current + if previous { n - 1 } else { 1 }) % n;
        self.anchor = self.hits[self.current].start;
        cx.emit(SearchEvent::Results { reveal: true });
        cx.notify();
    }

    fn toggle_excluded(&mut self, cx: &mut Context<Self>) {
        if let Some(hit) = self.current() {
            let start = hit.start;
            if !self.excluded.remove(&start) {
                self.excluded.insert(start);
            }
            self.refresh_preview(cx);
            cx.emit(SearchEvent::Results { reveal: false });
        }
    }

    fn plan_replacement(&self, all: bool, cx: &App) -> Option<Task<Result<Change, &'static str>>> {
        let field = self.replacement.as_ref()?;
        // Share the search snapshot across keystrokes, including for large documents.
        let hits = if !all {
            Arc::new(vec![
                self.current().filter(|hit| !self.excluded(hit))?.clone(),
            ])
        } else if self.excluded.is_empty() {
            self.hits.clone()
        } else {
            Arc::new(
                self.hits
                    .iter()
                    .filter(|hit| !self.excluded(hit))
                    .cloned()
                    .collect(),
            )
        };
        if hits.is_empty() {
            return None;
        }
        let query = self.query.clone();
        let source = self.source.clone();
        let value = field.read(cx).value();
        let preserve = self.preserve_case;
        Some(cx.background_spawn(async move { query.replace(&source, &hits, &value, preserve) }))
    }

    fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        self.preview_task = None;
        self.preview = None;
        cx.notify();
        if self.hits.is_empty() {
            return;
        }
        self.error = None;
        if !self.expanded || self.task.is_some() {
            return;
        }
        let Some(work) = self.plan_replacement(true, cx) else {
            return;
        };
        self.preview_task = Some(cx.spawn(async move |owner, cx| {
            let result = work.await;
            let _ = owner.update(cx, |bar, cx| {
                bar.preview_task = None;
                match result {
                    Ok(change) => bar.preview = Some(change),
                    Err(key) => bar.error = Some(key),
                }
                cx.notify();
            });
        }));
    }

    pub fn replacement_preview(&self) -> Option<(Span, String)> {
        let hit = self.current()?;
        if !self.expanded || !self.preview.as_ref()?.uses_capture {
            return None;
        }
        let text = if self.excluded(hit) {
            label("editor.search.excluded")
        } else {
            match self.preview.as_ref()?.replacement(hit) {
                None => label("editor.search.unchanged"),
                Some("") => label("editor.search.deletion"),
                Some(value) => preview_text(value),
            }
        };
        Some((hit.clone(), text))
    }

    fn replace(&mut self, all: bool, cx: &mut Context<Self>) {
        if self.task.is_some() {
            return;
        }
        // Apply the exact preview if ready. A quick Enter can precede its completion.
        if self.preview.as_ref().is_some_and(|p| p.edits.is_empty()) {
            return;
        }
        if all && let Some(change) = self.preview.take() {
            cx.emit(SearchEvent::Replace(change));
            return;
        }
        let Some(work) = self.plan_replacement(all, cx) else {
            return;
        };
        self.task = Some(cx.spawn(async move |owner, cx| {
            let result = work.await;
            let _ = owner.update(cx, |bar, cx| {
                bar.task = None;
                match result {
                    Ok(change) if !change.edits.is_empty() => cx.emit(SearchEvent::Replace(change)),
                    Ok(_) => bar.refresh_preview(cx),
                    Err(key) => bar.error = Some(key),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn applied(&mut self, change: &Change, cx: &mut Context<Self>) {
        self.anchor = change.edits.last().unwrap().1.end;
        self.source.text = change.text.clone();
        for r in &mut self.source.selection {
            *r = change.map(r.start, false)..change.map(r.end, true);
        }
        self.excluded = self
            .excluded
            .iter()
            .map(|&at| change.map(at, true))
            .collect();
        self.scan(true, cx);
    }
}

fn preview_text(value: &str) -> String {
    let mut chars = value.chars();
    let mut text: String = chars
        .by_ref()
        .take(80)
        .map(|ch| match ch {
            '\n' => '↵',
            '\r' => '␍',
            '\t' => '⇥',
            c => c,
        })
        .collect();
    if chars.next().is_some() {
        text.push('…');
    }
    if text.starts_with(' ') || text.ends_with(' ') {
        text = text.replace(' ', "·");
    }
    text
}
