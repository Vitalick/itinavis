//! Explicit search rooted at one live pane. Never run a recursive listing during render.
use super::*;
use gpui_kit::component::{
    Selectable,
    input::{Enter, InputEvent, InputState, MoveDown, MoveUp, TextareaState},
    scroll::ScrollableElement,
};
use itinavis_ui_components::Input;
mod archives;
mod content;
mod form;
mod index;
pub(super) mod masks;
mod panel;
pub(crate) mod plugins;
pub(super) use panel::{Reveal, SearchPanel};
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SearchStep {
    Find,
    Grep,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SearchReason {
    Scan(itinavis_files::ScanFailure),
    CurrentFolder,
    Selection,
    Metadata,
    ContentOptions(&'static str),
    Unverified,
    UncertainText,
    SingleFile,
}

impl SearchReason {
    fn merge(first: Option<Self>, next: Option<Self>) -> Option<Self> {
        // A scope choice (e.g. checking the selection) should never hide
        // a command failure in one of the selected folders.
        if matches!(next, Some(Self::Scan(_))) {
            next
        } else {
            first.or(next)
        }
    }

    fn description(self) -> String {
        label(match self {
            Self::Scan(reason) => return usage::failure_label(reason),
            Self::CurrentFolder => "search.progress.current_folder",
            Self::Selection => "search.progress.selection",
            Self::Metadata => "search.progress.metadata",
            Self::ContentOptions(key) => key,
            Self::Unverified => "search.progress.unverified",
            Self::UncertainText => "search.progress.uncertain_text",
            Self::SingleFile => "search.progress.single_file",
        })
    }
}

#[derive(Default)]
struct Batch {
    step: Option<SearchStep>,
    find_reason: Option<SearchReason>,
    grep_reason: Option<SearchReason>,
    server_tree: bool,
    server_text: bool,
    sftp_reads: usize,
    first_read: Option<PathBuf>,
    hits: Vec<PathBuf>,
    archive_targets: std::collections::HashMap<PathBuf, PathBuf>,
    visited: usize,
    skipped: usize,
    limited: bool,
    problem: Option<String>,
}

pub(crate) struct Search {
    pub(crate) expanded: bool,
    pub(crate) host: Option<WeakEntity<FilePane>>,
    collapsed: bool,
    help_open: bool,
    index_open: bool,
    pub(crate) pane: WeakEntity<FilePane>,
    root: Scope,
    _source_events: [Subscription; 2],
    focus_handle: FocusHandle,
    result_focus: FocusHandle,
    reveal_from: PathBuf,
    options: PaneOptions,
    fields: [SearchInput; FIELDS.len()],
    // Keep query text local to this tab, including on shared workstations.
    recent: [Vec<SharedString>; FIELDS.len()],
    submitted: Option<[SharedString; FIELDS.len()]>,
    rules: Rules,
    plugins: plugins::Editor,
    section: form::Section,
    presets: presets::Presets,
    index: index::Selection,
    results: Batch,
    result_view: Option<results::SearchResultsView>,
    cursor: Option<usize>,
    scroll: UniformListScrollHandle,
    scan: Scan,
    running: Option<Task<()>>,
    started: bool,
    stopped: bool,
    error: Option<String>,
}

// A completed search can outlive a file tab, but must never pin its SSH
// connection. Only the worker holds a strong source while it is scanning.
struct Scope {
    path: PathBuf,
    source: std::sync::Weak<dyn itinavis_files::FileSource>,
    remote: bool,
    unix_paths: bool,
    title: String,
}

impl Scope {
    fn matches(&self, location: &Location) -> bool {
        self.source.ptr_eq(&Arc::downgrade(&location.source))
    }

    fn display_path(&self, path: &Path) -> String {
        let text = self.source.upgrade().map_or_else(
            || path.to_string_lossy().into_owned(),
            |source| source.display_path(path),
        );
        if self.unix_paths {
            text.replace('\\', "/")
        } else {
            text
        }
    }
}

fn result_path(path: &Path, root: &Path, unix_paths: bool) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path).to_string_lossy();
    if unix_paths {
        relative.replace('\\', "/")
    } else {
        relative.into_owned()
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.scan.cancel();
    }
}

// Keep preset field IDs independent of the translation catalog.
const FIELDS: [(&str, &str); 11] = [
    ("search_mask", "search.names.mask"),
    ("search_content", "search.content.pattern"),
    ("search_min_size", "search.size.min"),
    ("search_max_size", "search.size.max"),
    ("search_roots", "search.scope.roots"),
    ("search_depth", "search.scope.depth"),
    ("search_exclude", "search.scope.exclude"),
    ("search_from", "search.date.from"),
    ("search_until", "search.date.until"),
    ("search_age", "search.date.age"),
    ("search_older", "search.date.older"),
];

#[derive(Clone)]
enum SearchInput {
    Line(Entity<InputState>),
    Content(Entity<TextareaState>),
}

impl SearchInput {
    fn value(&self, cx: &App) -> SharedString {
        match self {
            Self::Line(field) => field.read(cx).value(),
            Self::Content(field) => field.read(cx).value(),
        }
    }

    fn set_value(&self, value: SharedString, win: &mut Window, cx: &mut App) {
        match self {
            Self::Line(field) => field.update(cx, |f, cx| f.set_value(value, win, cx)),
            Self::Content(field) => field.update(cx, |f, cx| f.set_value(value, win, cx)),
        }
    }

    fn focus(&self, win: &mut Window, cx: &mut App) {
        match self {
            Self::Line(field) => field.update(cx, |f, cx| f.focus(win, cx)),
            Self::Content(field) => field.update(cx, |f, cx| f.focus(win, cx)),
        }
    }
}

// A disconnected SSH session can keep its file pane (and cached listing)
// alive. Notify searches by source entity, even across native windows.
pub(super) struct SearchOffline;
impl EventEmitter<SearchOffline> for FilePane {}

impl FilePane {
    pub fn disconnect_searches(&mut self, cx: &mut Context<Self>) {
        if !self.search_offline {
            self.search_offline = true;
            cx.emit(SearchOffline);
            cx.notify();
        }
    }

    pub fn search_files(&self, win: &mut Window, cx: &mut Context<Self>) {
        if !crate::ActivityKind::Search.enabled() || self.is_activity() {
            return;
        }
        let owner = cx.entity();
        let pane = owner.downgrade();
        let search = cx.new(|cx: &mut Context<Search>| {
            let fields = Search::inputs(Default::default(), win, cx);
            Search {
                expanded: false,
                host: None,
                collapsed: false,
                help_open: false,
                index_open: false,
                pane,
                root: Scope {
                    path: self.folder.path.clone(),
                    source: Arc::downgrade(&self.folder.source),
                    remote: self.folder.source.is_remote(),
                    unix_paths: self.folder.source.is_remote()
                        && !self.folder.source.virtual_directories(),
                    title: self.folder.display_path(),
                },
                focus_handle: cx.focus_handle(),
                result_focus: cx.focus_handle().tab_stop(true),
                _source_events: [
                    cx.observe_release(&owner, |s, _, cx| s.source_closed(cx)),
                    cx.subscribe(&owner, |s, _, _: &SearchOffline, cx| s.source_closed(cx)),
                ],
                reveal_from: self.folder.path.clone(),
                options: self.options,
                fields,
                submitted: None,
                recent: Default::default(),
                rules: Rules::default(),
                plugins: plugins::Editor::new(Default::default(), win, cx),
                section: form::Section::default(),
                presets: presets::Presets::new(win, cx),
                index: Default::default(),
                results: Batch::default(),
                result_view: None,
                cursor: None,
                scroll: Default::default(),
                scan: Default::default(),
                running: None,
                started: false,
                stopped: false,
                error: self
                    .search_offline
                    .then(|| label("search.results.source_closed")),
            }
        });
        self.open_search_tab(search, win, cx);
    }
}

impl Search {
    fn source_closed(&mut self, cx: &mut Context<Self>) {
        self.scan.cancel();
        self.running = None;
        self.stopped = false;
        self.error = Some(label("search.results.source_closed"));
        cx.notify();
    }

    fn inputs(
        values: [SharedString; FIELDS.len()],
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> [SearchInput; FIELDS.len()] {
        std::array::from_fn(|i| {
            let placeholder = label(if FIELDS[i].0 == "search_depth" {
                "search.scope.all_depths"
            } else {
                FIELDS[i].1
            });
            let value = values[i].clone();
            if FIELDS[i].0 == "search_content" {
                let field = cx.new(|cx| {
                    TextareaState::new(win, cx)
                        .auto_grow(1, 4)
                        .placeholder(placeholder)
                        .default_value(value)
                });
                cx.subscribe(&field, |s, _, event, cx| s.field_changed(event, cx))
                    .detach();
                SearchInput::Content(field)
            } else {
                let field = cx.new(|cx| {
                    InputState::new(win, cx)
                        .placeholder(placeholder)
                        .default_value(value)
                });
                cx.subscribe(&field, |s, _, event, cx| s.field_changed(event, cx))
                    .detach();
                SearchInput::Line(field)
            }
        })
    }

    fn field_changed(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change) && self.submitted.as_ref() != Some(&self.values(cx))
        {
            self.reset(cx);
        }
    }

    pub(crate) fn rebind(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.plugins = plugins::Editor::new(self.plugins.snapshot(cx), win, cx);
        self.fields = Self::inputs(self.values(cx), win, cx);
        let name = self.presets.name.read(cx).value();
        self.presets.name = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder(label("search.preset.name"))
                .default_value(name)
        });
        self.rebind_filter(win, cx);
    }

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
        let mask = self.fields[0].value(cx);
        let mask = if mask.is_empty() { "*" } else { mask.as_str() };
        format!("{mask} · {} · {}", self.results.hits.len(), self.root.title)
    }

    fn values(&self, cx: &App) -> [SharedString; FIELDS.len()] {
        self.fields.each_ref().map(|f| f.value(cx))
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.submitted = None;
        self.scan.cancel();
        self.running = None;
        self.results = Batch::default();
        self.result_view = None;
        self.error = self
            .location(cx)
            .is_none()
            .then(|| label("search.results.source_closed"));
        self.started = false;
        self.stopped = false;
        self.cursor = None;
        self.scroll = Default::default();
        cx.notify();
    }

    fn location(&self, cx: &App) -> Option<Location> {
        let owner = self.pane.upgrade()?;
        let pane = owner.read(cx);
        if pane.search_offline {
            return None;
        }
        let folder = &pane.folder;
        self.root
            .matches(folder)
            .then(|| folder.at(self.root.path.clone()))
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.location(cx) else {
            self.error = Some(label("search.results.source_closed"));
            cx.notify();
            return;
        };
        let values = self.values(cx);
        self.reset(cx);
        let query = match self.query(&root, cx) {
            Ok(query) => query,
            Err(key) => {
                self.error = Some(label(key));
                cx.notify();
                return;
            }
        };
        for i in [0, 1, 4, 6] {
            if values[i].is_empty()
                || (i == 1 && self.rules.without_text)
                || (i == 4 && self.rules.selected)
            {
                continue;
            }
            let list = &mut self.recent[i];
            list.retain(|v| v != &values[i]);
            list.insert(0, values[i].clone());
            list.truncate(12);
        }
        self.submitted = Some(values);
        self.scan = Scan::default();
        self.started = true;
        let (tx, rx) = async_channel::bounded(4);
        let (options, scan) = (self.options, self.scan.clone());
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
                        s.results.step = batch.step;
                        s.results.find_reason =
                            SearchReason::merge(s.results.find_reason, batch.find_reason);
                        s.results.grep_reason =
                            SearchReason::merge(s.results.grep_reason, batch.grep_reason);
                        s.results.sftp_reads += batch.sftp_reads;
                        if s.results.first_read.is_none() {
                            s.results.first_read = batch.first_read;
                        }
                        s.results.server_tree |= batch.server_tree;
                        s.results.server_text |= batch.server_text;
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
        let online = self.location(cx).is_some();
        let mut state = if busy {
            label("search.progress.running")
        } else if self.stopped {
            label("search.progress.stopped")
        } else if self.results.limited {
            label("search.progress.limited")
        } else if self.started {
            label("search.results.title")
        } else {
            String::new()
        };
        if self.started {
            let sftp = self
                .root
                .source
                .upgrade()
                .is_some_and(|s| s.parallel_tree_reads());
            let step = busy.then_some(self.results.step).flatten();
            let method = if step == Some(SearchStep::Find) {
                Some("search.progress.find_running")
            } else if step == Some(SearchStep::Grep) {
                Some("search.progress.grep_running")
            } else if sftp && self.results.server_text {
                Some("search.progress.ssh_text")
            } else if sftp && self.results.server_tree {
                Some("search.progress.ssh_tree")
            } else if self.results.find_reason.is_some() {
                Some("search.progress.sftp")
            } else if self.results.server_text {
                Some("search.progress.server_text")
            } else if self.results.server_tree {
                Some("search.progress.server_tree")
            } else {
                None
            };
            if let Some(key) = method {
                state = format!("{} · {state}", label(key));
            }
            state.push_str(&format!(
                " {}   ·   {} {}   ·   {} {}",
                self.results.hits.len(),
                label("search.progress.visited"),
                self.results.visited,
                label("search.progress.skipped"),
                self.results.skipped
            ));
        }
        let results = self.render_search_results(win, cx);
        div()
            .track_focus(&self.focus_handle)
            .size_full()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .capture_key_down(cx.listener(|s, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key == "f3"
                    && event.keystroke.modifiers == Modifiers::default()
                    && PaneCommand::View.available()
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
                    .flex()
                    .flex_shrink_0()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(self.root.title.clone()),
                    )
                    .child(
                        Button::new("search-go")
                            .small()
                            .disabled(!busy && !online)
                            .primary()
                            .label(label(if busy {
                                "search.progress.stop"
                            } else {
                                "search.start"
                            }))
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
                    ),
            )
            .child(self.criteria(cx))
            .when(self.started, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .child(div().min_w_0().flex_1().truncate().text_xs().child(state))
                        .when(
                            online
                                && self.first_result().is_some()
                                && PaneCommand::View.available(),
                            |d| {
                                d.child(
                                    Button::new("result-preview")
                                        .small()
                                        .ghost()
                                        .label(format!("{}  F3", label("common.preview")))
                                        .on_click(cx.listener(|s, _, win, cx| {
                                            if let Some(i) = s.cursor.or_else(|| s.first_result()) {
                                                s.preview(i, win, cx);
                                            }
                                        })),
                                )
                            },
                        )
                        .when(online && self.first_result().is_some(), |d| {
                            d.child(
                                Button::new("search-show-panel")
                                    .small()
                                    .label(label("search.results.show_panel"))
                                    .on_click(cx.listener(|s, _, win, cx| s.show_results(win, cx))),
                            )
                        }),
                )
            })
            .when_some(self.results.find_reason, |d, reason| {
                d.child(usage::scan_note(
                    "search-find-reason",
                    format!(
                        "{} · {}",
                        label("search.progress.find_fallback"),
                        reason.description()
                    ),
                    cx,
                ))
            })
            .when_some(self.results.grep_reason, |d, reason| {
                let mut note = format!(
                    "{} · {}",
                    label("search.progress.grep_fallback"),
                    reason.description()
                );
                if let Some(path) = &self.results.first_read {
                    note.push_str(&format!(
                        " · {} {} · {} {}",
                        label("search.progress.checked"),
                        self.results.sftp_reads,
                        label("search.progress.first_read"),
                        path.display()
                    ));
                }
                d.child(usage::scan_note("search-grep-reason", note, cx))
            })
            .when_some(
                self.error.clone().or_else(|| self.results.problem.clone()),
                |d, error| d.child(div().text_color(cx.theme().danger).truncate().child(error)),
            )
            .when(self.started, |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_h_0()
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
                        .child(label(if self.root.remote {
                            "search.results.remote_hint"
                        } else {
                            "search.results.hint"
                        })),
                )
            })
    }
}
