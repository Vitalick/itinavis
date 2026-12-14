//! Explicit search rooted at one live pane. Never run a recursive listing during render.
use super::*;
use gpui_kit::component::{
    Selectable, WindowExt,
    input::{Enter, Input, InputState, MoveDown, MoveUp},
    scroll::ScrollableElement,
};
mod archives;
mod content;
mod form;
#[cfg(windows)]
mod index;
mod masks;
mod panel;
pub(super) use panel::{Panel, Reveal};
mod presets;
mod query;
mod results;
mod walk;

use content::{Content, contains};
use query::{Criteria, Query, Rules};
use std::io::{self, Read};
use walk::walk;

#[cfg(test)]
mod advanced;
#[cfg(test)]
mod tests;

const MAX_RESULTS: usize = 20_000;
const BLOCK: usize = 64 * 1024;

#[derive(Default)]
struct Batch {
    hits: Vec<PathBuf>,
    archive_targets: std::collections::HashMap<PathBuf, PathBuf>,
    visited: usize,
    skipped: usize,
    limited: bool,
    problem: Option<String>,
}

pub(crate) struct Search {
    pub(crate) expanded: bool,
    pane: WeakEntity<FilePane>,
    root: Location,
    reveal_from: PathBuf,
    options: PaneOptions,
    fields: [Entity<InputState>; FIELDS.len()],
    submitted: Option<[SharedString; FIELDS.len()]>,
    rules: Rules,
    section: form::Section,
    presets: presets::Presets,
    #[cfg(windows)]
    index: index::Selection,
    results: Batch,
    result_view: Option<results::View>,
    cursor: Option<usize>,
    scroll: UniformListScrollHandle,
    scan: Scan,
    running: Option<Task<()>>,
    started: bool,
    stopped: bool,
    error: Option<String>,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.scan.cancel();
    }
}

const FIELDS: [&str; 10] = [
    "search_mask",
    "search_content",
    "search_min_size",
    "search_max_size",
    "search_roots",
    "search_depth",
    "search_exclude",
    "search_from",
    "search_until",
    "search_age",
];

impl FilePane {
    pub fn search_files(&self, win: &mut Window, cx: &mut Context<Self>) {
        let fields =
            FIELDS.map(|key| cx.new(|cx| InputState::new(win, cx).placeholder(label(key))));
        let pane = cx.weak_entity();
        let search = cx.new(|cx: &mut Context<Search>| {
            for field in &fields {
                cx.subscribe(field, |s, _, event, cx| {
                    if matches!(event, gpui_kit::component::input::InputEvent::Change)
                        && s.submitted.as_ref() != Some(&s.values(cx))
                    {
                        s.reset(cx);
                    }
                })
                .detach();
            }
            Search {
                expanded: false,
                pane,
                root: self.folder.clone(),
                reveal_from: self.folder.path.clone(),
                options: self.options,
                fields,
                submitted: None,
                rules: Rules::default(),
                section: form::Section::default(),
                presets: presets::Presets::new(win, cx),
                #[cfg(windows)]
                index: Default::default(),
                results: Batch::default(),
                result_view: None,
                cursor: None,
                scroll: Default::default(),
                scan: Default::default(),
                running: None,
                started: false,
                stopped: false,
                error: None,
            }
        });
        self.activities.add_search(search, win, cx);
    }
}

impl Search {
    pub(crate) fn focus(&mut self, win: &mut Window, cx: &mut App) {
        if let Some(pane) = self.pane.upgrade() {
            self.reveal_from.clone_from(&pane.read(cx).folder.path);
        }
        self.focus_criteria(win, cx);
    }

    pub(crate) fn status(&self) -> crate::activity::Status {
        use crate::activity::Status;
        if self.running.is_some() {
            Status::Running
        } else if self.stopped {
            Status::Stopped
        } else if self.error.is_some() || self.results.problem.is_some() {
            Status::Failed
        } else if self.started {
            Status::Done
        } else {
            Status::Draft
        }
    }

    pub(crate) fn summary(&self, cx: &App) -> String {
        let mask = self.fields[0].read(cx).value();
        let mask = if mask.is_empty() { "*" } else { mask.as_str() };
        format!(
            "{mask} · {} · {}",
            self.results.hits.len(),
            self.root.source.display_path(&self.root.path)
        )
    }

    fn values(&self, cx: &App) -> [SharedString; FIELDS.len()] {
        self.fields.each_ref().map(|f| f.read(cx).value())
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.submitted = None;
        self.scan.cancel();
        self.running = None;
        self.results = Batch::default();
        self.result_view = None;
        self.error = None;
        self.started = false;
        self.stopped = false;
        self.cursor = None;
        self.scroll = Default::default();
        cx.notify();
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let values = self.values(cx);
        self.reset(cx);
        self.submitted = Some(values.clone());
        let query = match self.query(cx) {
            Ok(query) => query,
            Err(key) => {
                self.error = Some(label(key));
                cx.notify();
                return;
            }
        };
        self.scan = Scan::default();
        self.started = true;
        let (tx, rx) = async_channel::bounded(4);
        let (root, options, scan) = (self.root.clone(), self.options, self.scan.clone());
        let job = cx.background_spawn(async move {
            walk(root, options, query, scan, tx);
        });
        self.running = Some(cx.spawn(async move |owner, cx| {
            while let Ok(batch) = rx.recv().await {
                if owner
                    .update(cx, |s, cx| {
                        s.results.hits.extend(batch.hits);
                        s.results.archive_targets.extend(batch.archive_targets);
                        s.results.visited += batch.visited;
                        s.results.skipped += batch.skipped;
                        s.results.problem = s.results.problem.take().or(batch.problem);
                        s.results.limited |= batch.limited;
                        cx.notify()
                    })
                    .is_err()
                {
                    return;
                }
            }
            job.await;
            let _ = owner.update(cx, |s, cx| {
                s.running = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(crate) fn confirm(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.presets.name.focus_handle(cx).is_focused(win) {
            self.save_preset(cx);
            return;
        }
        if self.filter_focused(win, cx) {
            if let Some(i) = self.cursor.or_else(|| self.first_result()) {
                self.reveal(i, win, cx);
            }
            return;
        }
        if let Some(i) = self.cursor
            && self.submitted.as_ref() == Some(&self.values(cx))
        {
            self.reveal(i, win, cx)
        } else {
            self.start(cx)
        }
    }
}

impl Render for Search {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.running.is_some();
        let mut state = if busy {
            label("search_running")
        } else if self.stopped {
            label("search_stopped")
        } else if self.results.limited {
            label("search_limited")
        } else if self.started {
            label("search_results")
        } else {
            String::new()
        };
        if self.started {
            state.push_str(&format!(
                " {}   ·   {} {}   ·   {} {}",
                self.results.hits.len(),
                label("search_visited"),
                self.results.visited,
                label("search_skipped"),
                self.results.skipped
            ));
        }
        let results = self.result_list(win, cx);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .capture_key_down(cx.listener(|s, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key == "f3" && event.keystroke.modifiers == Modifiers::default()
                {
                    if let Some(i) = s.cursor.or_else(|| s.first_result()) {
                        s.preview(i, win, cx);
                    }
                    win.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|s, _: &Enter, win, cx| {
                s.confirm(win, cx);
                cx.stop_propagation()
            }))
            .capture_action(cx.listener(|s, _: &MoveDown, _, cx| s.step(false, cx)))
            .capture_action(cx.listener(|s, _: &MoveUp, _, cx| s.step(true, cx)))
            .child(
                div()
                    .text_xs()
                    .text_ellipsis_middle()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(self.root.source.display_path(&self.root.path)),
            )
            .child(self.criteria(win, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("search-go")
                            .small()
                            .primary()
                            .label(label(if busy { "search_stop" } else { "find" }))
                            .on_click(cx.listener(|s, _, _, cx| {
                                if s.running.is_some() {
                                    s.scan.cancel();
                                    s.running = None;
                                    s.stopped = true;
                                    cx.notify()
                                } else {
                                    s.start(cx)
                                }
                            })),
                    )
                    .child(div().min_w_0().flex_1().truncate().text_xs().child(state))
                    .when(self.first_result().is_some(), |d| {
                        d.child(
                            Button::new("result-preview")
                                .small()
                                .ghost()
                                .label(format!("{}  F3", label("preview")))
                                .on_click(cx.listener(|s, _, win, cx| {
                                    if let Some(i) = s.cursor.or_else(|| s.first_result()) {
                                        s.preview(i, win, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new("search-show-panel")
                                .small()
                                .label(label("search_show_panel"))
                                .on_click(cx.listener(|s, _, win, cx| s.show_results(win, cx))),
                        )
                    }),
            )
            .when_some(
                self.error.clone().or_else(|| self.results.problem.clone()),
                |d, error| d.child(div().text_color(cx.theme().danger).truncate().child(error)),
            )
            .child(
                div()
                    .h({
                        let available = (win.viewport_size().height - px(412.)).max(px(84.));
                        if self.expanded {
                            available
                        } else {
                            available.min(px(350.))
                        }
                    })
                    .relative()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_md()
                    .child(results),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label(if self.root.source.is_remote() {
                        "search_remote_hint"
                    } else {
                        "search_hint"
                    })),
            )
    }
}
