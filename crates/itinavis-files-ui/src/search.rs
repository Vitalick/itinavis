//! Explicit search rooted at one live pane. Never run a recursive listing during render.
use super::*;
use gpui_kit::component::{
    Selectable, WindowExt,
    input::{Enter, Input, InputState, MoveDown, MoveUp},
    scroll::ScrollableElement,
};
use regex::{Regex, RegexBuilder, bytes};
use std::io::{self, Read};

#[cfg(test)]
mod tests;

const MAX_RESULTS: usize = 20_000;
const BLOCK: usize = 64 * 1024;

struct Query {
    name: Regex,
    text: Option<bytes::Regex>,
    recursive: bool,
    min: Option<u64>,
    max: Option<u64>,
}

impl Query {
    fn new(fields: [&str; 4], recursive: bool, case: bool) -> Result<Self, &'static str> {
        let [pattern, content, min, max] = fields;
        let number = |s: &str| {
            let s = s.trim();
            if s.is_empty() {
                Ok(None)
            } else {
                s.parse::<u64>().map(Some).map_err(|_| "search_numbers")
            }
        };
        let (min, max) = (number(min)?, number(max)?);
        if min.zip(max).is_some_and(|(lo, hi)| lo > hi) {
            return Err("search_numbers");
        }
        if pattern.len() > 4096 || content.len() > 4096 {
            return Err("search_too_long");
        }
        let mut masks = Vec::new();
        for token in pattern.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let escaped = regex::escape(token);
            masks.push(if token == "*.*" {
                String::from(".*")
            } else if token.contains(['*', '?']) {
                format!(r"\A{}\z", escaped.replace(r"\*", ".*").replace(r"\?", "."))
            } else {
                escaped
            });
        }
        let name = RegexBuilder::new(&masks.join("|"))
            .case_insensitive(!case)
            .dot_matches_new_line(true)
            .build()
            .map_err(|_| "search_too_long")?;
        let text = if content.is_empty() {
            None
        } else {
            Some(
                bytes::RegexBuilder::new(&regex::escape(content))
                    .case_insensitive(!case)
                    .build()
                    .map_err(|_| "search_too_long")?,
            )
        };
        Ok(Self {
            name,
            text,
            recursive,
            min,
            max,
        })
    }

    fn accepts(&self, item: &Entry) -> bool {
        self.min.is_none_or(|m| item.size.is_some_and(|n| n >= m))
            && self.max.is_none_or(|m| item.size.is_some_and(|n| n <= m))
            && item
                .path
                .file_name()
                .is_some_and(|s| self.name.is_match(&s.to_string_lossy()))
    }
}

fn contains(mut input: impl Read, text: &bytes::Regex, scan: &Scan) -> io::Result<bool> {
    // A Unicode case fold can change the number of bytes in a match.
    let overlap = (text.as_str().len() * 4).min(BLOCK);
    let mut buffer = vec![0; BLOCK + overlap];
    let mut kept = 0;
    while !scan.is_cancelled() {
        let n = input.read(&mut buffer[kept..])?;
        if n == 0 {
            break;
        }
        let end = kept + n;
        if text.is_match(&buffer[..end]) {
            return Ok(true);
        }
        kept = overlap.min(end);
        buffer.copy_within(end - kept..end, 0);
    }
    Ok(false)
}

#[derive(Default)]
struct Batch {
    hits: Vec<PathBuf>,
    visited: usize,
    skipped: usize,
    limited: bool,
    problem: Option<String>,
}

fn walk(
    root: Location,
    options: PaneOptions,
    q: Query,
    scan: Scan,
    send: async_channel::Sender<Batch>,
) {
    let mut pending = vec![root.path.clone()];
    let mut batch = Batch::default();
    let mut count = 0;
    let mut tick = std::time::Instant::now();
    'walk: while let Some(dir) = pending.pop() {
        if scan.is_cancelled() {
            return;
        }
        let items = match root.source.list_tree(&dir) {
            Ok(items) => items,
            Err(e) => {
                batch.skipped += 1;
                batch.problem.get_or_insert_with(|| e.to_string());
                continue;
            }
        };
        for item in items {
            if scan.is_cancelled() {
                return;
            }
            if item.kind == Kind::Other || !filter::visible(&item, "", options) {
                continue;
            }
            if item.path.parent() != Some(&dir) || item.path.file_name().is_none() {
                batch.skipped += 1;
                continue;
            }
            batch.visited += 1;
            if q.recursive && item.kind == Kind::Folder {
                pending.push(item.path.clone());
            }
            let hit = q.accepts(&item)
                && match &q.text {
                    None => true,
                    Some(_) if item.kind != Kind::File => false,
                    Some(text) => match root
                        .source
                        .open(&item.path)
                        .and_then(|input| contains(input, text, &scan))
                    {
                        Ok(found) => found,
                        Err(e) => {
                            batch.skipped += 1;
                            batch.problem.get_or_insert_with(|| e.to_string());
                            false
                        }
                    },
                };
            if hit {
                batch.hits.push(item.path);
                count += 1;
                if count == MAX_RESULTS {
                    batch.limited = true;
                    break 'walk;
                }
            }
            if batch.hits.len() >= 256 || tick.elapsed() >= Duration::from_millis(100) {
                if send.send_blocking(std::mem::take(&mut batch)).is_err() {
                    return;
                }
                tick = std::time::Instant::now();
            }
        }
    }
    let _ = send.send_blocking(batch);
}

struct Search {
    pane: WeakEntity<FilePane>,
    root: Location,
    options: PaneOptions,
    fields: [Entity<InputState>; 4],
    submitted: Option<[SharedString; 4]>,
    recursive: bool,
    case: bool,
    results: Batch,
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

const FIELDS: [&str; 4] = ["search_mask", "search_content", "min_bytes", "snapshot_max"];

impl FilePane {
    pub fn search_files(&self, win: &mut Window, cx: &mut Context<Self>) {
        let fields =
            FIELDS.map(|key| cx.new(|cx| InputState::new(win, cx).placeholder(label(key))));
        let focus = fields[0].clone();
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
                pane,
                root: self.folder.clone(),
                options: self.options,
                fields,
                submitted: None,
                recursive: true,
                case: false,
                results: Batch::default(),
                cursor: None,
                scroll: Default::default(),
                scan: Default::default(),
                running: None,
                started: false,
                stopped: false,
                error: None,
            }
        });
        win.open_dialog(cx, move |d, win, _| {
            d.title(label("search_files"))
                .width((win.viewport_size().width - px(64.)).min(px(850.)))
                .on_ok({
                    let search = search.clone();
                    move |_, win, cx| {
                        search.update(cx, |s, cx| s.confirm(win, cx));
                        false
                    }
                })
                .child(search.clone())
        });
        win.on_next_frame(move |win, cx| focus.update(cx, |field, cx| field.focus(win, cx)));
    }
}

impl Search {
    fn values(&self, cx: &App) -> [SharedString; 4] {
        self.fields.each_ref().map(|f| f.read(cx).value())
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.submitted = None;
        self.scan.cancel();
        self.running = None;
        self.results = Batch::default();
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
        let query = match Query::new(
            values.each_ref().map(|s| s.as_str()),
            self.recursive,
            self.case,
        ) {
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

    fn reveal(&mut self, i: usize, win: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.results.hits.get(i).cloned() else {
            return;
        };
        let Some(parent) = path.parent().map(Path::to_owned) else {
            return;
        };
        let result = self
            .pane
            .update(cx, |p, cx| {
                if !p.ready()
                    || p.is_computer()
                    || !Arc::ptr_eq(&p.folder.source, &self.root.source)
                    || p.folder.path != self.root.path
                {
                    return Err("map_changed");
                }
                if p.path_locked() && p.folder.path != parent {
                    return Err("tab_path_locked");
                }
                p.clear_filter(cx);
                p.navigate(parent, Some(path), cx);
                Ok(())
            })
            .unwrap_or(Err("map_changed"));
        match result {
            Ok(()) => {
                self.scan.cancel();
                win.close_dialog(cx);
            }
            Err(key) => {
                self.error = Some(label(key));
                cx.notify();
            }
        }
    }

    fn confirm(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.cursor
            && self.submitted.as_ref() == Some(&self.values(cx))
        {
            self.reveal(i, win, cx)
        } else {
            self.start(cx)
        }
    }

    fn step(&mut self, up: bool, cx: &mut Context<Self>) {
        let Some(last) = self.results.hits.len().checked_sub(1) else {
            return;
        };
        let next = if up {
            self.cursor.map_or(last, |i| i.saturating_sub(1))
        } else {
            self.cursor.map_or(0, |i| (i + 1).min(last))
        };
        self.cursor = Some(next);
        self.scroll.scroll_to_item(next, ScrollStrategy::Top);
        cx.notify();
        cx.stop_propagation();
    }
}

impl Render for Search {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.running.is_some();
        let field = |i: usize| {
            div().min_w_0().flex_1().child(
                Input::new(&self.fields[i])
                    .id(FIELDS[i])
                    .aria_label(label(FIELDS[i]))
                    .small(),
            )
        };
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
        let results = uniform_list(
            "search-results",
            self.results.hits.len(),
            cx.processor(|s, range: Range<usize>, _, cx| {
                range
                    .map(|i| {
                        let path = &s.results.hits[i];
                        let text = path
                            .strip_prefix(&s.root.path)
                            .unwrap_or(path)
                            .display()
                            .to_string();
                        let selected = s.cursor == Some(i);
                        div()
                            .id(("search-result", i))
                            .test_support()
                            .role(Role::Button)
                            .aria_label(text.clone())
                            .h_7()
                            .flex()
                            .items_center()
                            .px_2()
                            .cursor_pointer()
                            .when(selected, |d| {
                                d.bg(cx.theme().primary)
                                    .text_color(cx.theme().primary_foreground)
                            })
                            .when(!selected, |d| d.hover(|h| h.bg(cx.theme().muted)))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .text_ellipsis_middle()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(text),
                            )
                            .on_click(cx.listener(move |s, _, win, cx| s.reveal(i, win, cx)))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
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
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(field(0))
                    .child(field(1)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(field(2))
                    .child(field(3))
                    .child(
                        Button::new("search-subfolders")
                            .small()
                            .selected(self.recursive)
                            .label(label("search_subfolders"))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.recursive = !s.recursive;
                                s.reset(cx)
                            })),
                    )
                    .child(
                        Button::new("search-case")
                            .small()
                            .selected(self.case)
                            .label(label("search_case"))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.case = !s.case;
                                s.reset(cx)
                            })),
                    ),
            )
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
                    .child(div().min_w_0().flex_1().truncate().text_xs().child(state)),
            )
            .when_some(
                self.error.clone().or_else(|| self.results.problem.clone()),
                |d, error| d.child(div().text_color(cx.theme().danger).truncate().child(error)),
            )
            .child(
                div()
                    .h((win.viewport_size().height - px(350.)).clamp(px(84.), px(425.)))
                    .relative()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_md()
                    .child(results)
                    .vertical_scrollbar(&self.scroll),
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
