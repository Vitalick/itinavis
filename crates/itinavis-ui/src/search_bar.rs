//! One retained bar per tab. Matches are UTF-8 byte ranges in a snapshot,
//! independent of the visible selection used to reveal the current hit.
use super::*;
use gpui_kit::component::input::TextareaState;
pub(crate) use matches::Source;
use matches::{Change, Query, Span};
use std::collections::BTreeSet;

mod matches;
mod view;

pub(crate) enum SearchEvent {
    Results { reveal: bool },
    Replace(Change),
    Close,
}

pub(crate) struct SearchBar {
    field: Entity<TextareaState>,
    replacement: Option<Entity<TextareaState>>,
    terminal: bool,
    expanded: bool,
    preserve_case: bool,
    source: Source,
    query: Query,
    hits: Vec<Span>,
    excluded: BTreeSet<usize>,
    current: usize,
    error: Option<&'static str>,
    task: Option<Task<()>>,
    anchor: usize,
    pending_step: Option<bool>,
}

impl EventEmitter<SearchEvent> for SearchBar {}

impl SearchBar {
    pub(crate) fn new(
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
            cx.new(|cx| {
                TextareaState::new(win, cx)
                    .auto_grow(1, 4)
                    .placeholder(label("editor.search.literal"))
            })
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
            hits: Vec::new(),
            excluded: BTreeSet::new(),
            current: 0,
            error: None,
            task: None,
            anchor,
            pending_step: None,
        }
    }

    pub(crate) fn open(
        &mut self,
        regex: Option<bool>,
        replace: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(regex) = regex {
            self.query.regex = regex;
            self.expanded = replace && self.replacement.is_some();
            self.refresh(cx);
        }
        let field = self.field.clone();
        field.update(cx, |s, cx| {
            s.focus(win, cx);
            s.select_all(win, cx);
        });
        cx.notify();
    }

    pub(crate) fn source(&self) -> &Source {
        &self.source
    }
    pub(crate) fn suspend(&mut self) {
        self.task = None;
        self.hits.clear();
        self.source = Source::default();
        self.query.selection_only = false;
        self.pending_step = None;
    }
    pub(crate) fn hits(&self) -> &[Span] {
        &self.hits
    }
    pub(crate) fn current(&self) -> Option<&Span> {
        self.hits.get(self.current)
    }
    pub(crate) fn excluded(&self, hit: &Span) -> bool {
        self.excluded.contains(&hit.start)
    }

    pub(crate) fn update_source(&mut self, source: Source, reveal: bool, cx: &mut Context<Self>) {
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
        self.hits.clear();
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
                        bar.hits = hits;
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

    pub(crate) fn navigate(&mut self, previous: bool, cx: &mut Context<Self>) {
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
            cx.emit(SearchEvent::Results { reveal: false });
            cx.notify();
        }
    }

    fn replace(&mut self, all: bool, cx: &mut Context<Self>) {
        let Some(field) = &self.replacement else {
            return;
        };
        if self.task.is_some() {
            return;
        }
        let hits: Vec<_> = self
            .hits
            .iter()
            .filter(|hit| !self.excluded(hit) && (all || Some(*hit) == self.current()))
            .cloned()
            .collect();
        if hits.is_empty() {
            return;
        }
        let query = self.query.clone();
        let source = self.source.clone();
        let value = field.read(cx).value();
        let preserve = self.preserve_case;
        let work =
            cx.background_spawn(async move { query.replace(&source, &hits, &value, preserve) });
        self.task = Some(cx.spawn(async move |owner, cx| {
            let result = work.await;
            let _ = owner.update(cx, |bar, cx| {
                bar.task = None;
                match result {
                    Ok(change) => cx.emit(SearchEvent::Replace(change)),
                    Err(key) => bar.error = Some(key),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(crate) fn applied(&mut self, change: &Change, cx: &mut Context<Self>) {
        self.anchor = change.map(change.edits.last().unwrap().0.end, true);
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
