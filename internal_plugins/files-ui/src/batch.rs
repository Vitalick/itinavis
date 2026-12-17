//! A rename tab holds a fixed selection. Editing the plan never writes to the source.
use super::*;
use crate::activity::Status;
use gpui_kit::component::{
    WindowExt,
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
};
use itinavis_ui_components::DropdownMenu;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;

mod fields;
mod names;
mod ops;
mod rename;
mod replace;
mod table;
mod tools;
mod view;

const INPUTS: [&str; 8] = [
    "batch.mask.name",
    "batch.mask.ext",
    "batch.replace.find",
    "batch.replace.with",
    "batch.counter.start",
    "batch.counter.step",
    "batch.counter.digits",
    "batch.preset",
];
type Inputs = [Entity<InputState>; 8];
const LIMIT: usize = 4096;

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Pattern {
    masks: rename::Masks,
    search: replace::Search,
}
impl Pattern {
    fn inputs(&self, preset: String) -> [String; 8] {
        let m = &self.masks;
        [
            m.name.clone(),
            m.extension.clone(),
            self.search.find.clone(),
            self.search.replacement.clone(),
            m.start.to_string(),
            m.step.to_string(),
            m.digits.to_string(),
            preset,
        ]
    }
}

#[derive(Default)]
struct Preview {
    names: Vec<String>,
    errors: Vec<Option<&'static str>>,
    changed: usize,
    conflicts: usize,
}

fn filename(entry: &Entry) -> String {
    entry
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn preview(
    folder: &Location,
    items: &[Entry],
    listing: &[Entry],
    pattern: &Pattern,
    manual: Option<&[String]>,
) -> Result<Preview, String> {
    let mut invalid = vec![None; items.len()];
    let names = if let Some(names) = manual {
        if names.len() != items.len() {
            return Err(label("batch.names.count"));
        }
        names.to_vec()
    } else {
        let m = &pattern.masks;
        if m.name.len() > LIMIT || m.extension.len() > LIMIT {
            return Err(label("batch.error.too_long"));
        }
        let matcher = pattern.search.compile().map_err(label)?;
        let values = if m.name.contains("[=") || m.extension.contains("[=") {
            fields::values(
                !folder.source.is_remote() && folder.source.local_staging(),
                items,
                m,
            )
            .map_err(|e| e.to_string())?
        } else {
            Vec::new()
        };
        items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                m.transform(
                    item,
                    i,
                    |name| matcher.apply(name),
                    |key| values.get(i)?.get(key).cloned(),
                )
                .unwrap_or_else(|e| {
                    invalid[i] = Some(e);
                    filename(item)
                })
            })
            .collect()
    };
    let mut errors = ops::check(folder, items, &names, listing);
    for (issue, problem) in errors.iter_mut().zip(invalid) {
        if problem.is_some() {
            *issue = problem;
        }
    }
    let changed = items
        .iter()
        .zip(&names)
        .filter(|(entry, n)| entry.path.file_name() != Some(std::ffi::OsStr::new(n)))
        .count();
    let conflicts = errors.iter().filter(|e| e.is_some()).count();
    Ok(Preview {
        names,
        errors,
        changed,
        conflicts,
    })
}

struct Record {
    entries: Arc<Vec<Entry>>,
    identities: Vec<Option<u128>>,
    before: Vec<String>,
}

pub(super) struct Batch {
    pub(super) pane: WeakEntity<FilePane>,
    pub(super) host: Option<WeakEntity<FilePane>>,
    pub(super) expanded: bool,
    pub(super) busy: bool,
    folder: Location,
    source: std::sync::Weak<dyn itinavis_files::FileSource>,
    blocked: Option<&'static str>,
    first_focus: bool,
    focus_handle: FocusHandle,
    display_path: SharedString,
    loading_names: bool,
    items: Arc<Vec<Entry>>,
    listing: Arc<Vec<Entry>>,
    pattern: Pattern,
    inputs: Inputs,
    snapshot: [String; 8],
    manual: Option<Vec<String>>,
    preview: Preview,
    pending: bool,
    revision: u64,
    undo: Vec<Record>,
    log: Vec<String>,
    show_log: bool,
    show_help: bool,
    show_presets: bool,
    presets: BTreeMap<String, Pattern>,
    properties: Vec<(String, String)>,
    editor: Option<PathBuf>,
    status: Option<String>,
    error: Option<String>,
    sorted: Option<(usize, bool)>,
    history: [Vec<String>; 4],
    scroll: UniformListScrollHandle,
    horizontal: ScrollHandle,
}

impl Batch {
    pub(super) fn status(&self) -> Status {
        if self.busy {
            Status::Running
        } else if self.error.is_some() {
            Status::Failed
        } else if !self.log.is_empty() {
            Status::Done
        } else {
            Status::Draft
        }
    }
    pub(super) fn summary(&self) -> String {
        format!("{} · {}", self.items.len(), self.display_path)
    }
    pub(super) fn expand(&mut self, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        if let Some(host) = &self.host {
            let _ = host.update(cx, |_, cx| cx.emit(PaneEvent::ExpandActivity));
        }
        cx.notify();
    }
    fn close(&self, cx: &mut Context<Self>) {
        if !self.busy
            && let Some(host) = &self.host
        {
            let _ = host.update(cx, |_, cx| cx.emit(PaneEvent::CloseActivity));
        }
    }

    pub(super) fn new(
        owner: &FilePane,
        pane: &Entity<FilePane>,
        folder: Location,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pattern = Pattern::default();
        let inputs = Self::inputs(pattern.inputs(String::new()), win, cx);
        let items = Arc::new(owner.selected_items());
        let listing = Arc::new(owner.entries.iter().chain(&owner.hidden).cloned().collect());
        if folder.source.is_remote() {
            cx.observe_release(pane, |s, _, cx| s.disconnect(cx))
                .detach();
            cx.subscribe(pane, |s, _, _: &search::SearchOffline, cx| s.disconnect(cx))
                .detach();
        }
        let local = !folder.source.is_remote() && folder.source.local_staging();
        let available = cx.background_spawn(async move { fields::available(local) });
        cx.spawn(async move |this, cx| {
            let fields = available.await;
            let _ = this.update(cx, |s, cx| {
                s.properties = fields;
                cx.notify();
            });
        })
        .detach();
        let mut batch = Self {
            pane: pane.downgrade(),
            host: None,
            source: Arc::downgrade(&owner.folder.source),
            blocked: None,
            first_focus: true,
            focus_handle: cx.focus_handle(),
            display_path: owner.folder.display_path().into(),
            loading_names: false,
            folder,
            items,
            listing,
            inputs,
            snapshot: pattern.inputs(String::new()),
            pattern,
            expanded: false,
            busy: false,
            pending: false,
            revision: 0,
            manual: None,
            preview: Preview::default(),
            undo: vec![],
            log: vec![],
            show_log: false,
            show_help: false,
            show_presets: false,
            presets: BTreeMap::new(),
            properties: vec![],
            editor: None,
            status: None,
            error: None,
            sorted: None,
            history: Default::default(),
            scroll: Default::default(),
            horizontal: Default::default(),
        };
        batch.sync_presets(None, cx);
        batch.recalculate(cx);
        batch
    }
    fn inputs(values: [String; 8], win: &mut Window, cx: &mut Context<Self>) -> Inputs {
        std::array::from_fn(|i| {
            let field = cx.new(|cx| {
                InputState::new(win, cx)
                    .default_value(values[i].clone())
                    .placeholder(label(INPUTS[i]))
            });
            if i == 7 {
                cx.subscribe(&field, |_, _, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        cx.notify();
                    }
                })
                .detach();
            } else {
                cx.subscribe(&field, |s, _, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) && !s.busy && !s.current(cx) {
                        s.manual = None;
                        s.recalculate(cx);
                    }
                })
                .detach();
            }
            field
        })
    }
    pub(super) fn rebind(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.inputs = Self::inputs(self.values(cx), win, cx);
    }
    pub(super) fn focus(&mut self, win: &mut Window, cx: &mut App) {
        if self.manual.is_some() || self.loading_names {
            return win.focus(&self.focus_handle, cx);
        }
        self.inputs[0].update(cx, |input, cx| {
            input.focus(win, cx);
            if self.first_focus {
                input.select_all(win, cx);
            }
        });
        self.first_focus = false;
    }
    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.blocked.get_or_insert("batch.error.disconnected");
        cx.notify();
    }
    fn text(&self, index: usize, cx: &App) -> String {
        self.inputs[index].read(cx).value().to_string()
    }
    fn values(&self, cx: &App) -> [String; 8] {
        std::array::from_fn(|i| self.text(i, cx))
    }
    fn current(&self, cx: &App) -> bool {
        (0..7).all(|i| self.inputs[i].read(cx).value().as_ref() == self.snapshot[i].as_str())
    }
    fn read_pattern(&mut self, cx: &App) -> Result<(), String> {
        let [name, extension, find, replacement, start, step, digits, _] = self.values(cx);
        let bad = || label("batch.error.bad_count");
        let m = &mut self.pattern.masks;
        m.name = name;
        m.extension = extension;
        let search = &mut self.pattern.search;
        search.find = find;
        search.replacement = replacement;
        m.start = start.parse().map_err(|_| bad())?;
        m.step = step.parse().map_err(|_| bad())?;
        m.digits = digits.parse().map_err(|_| bad())?;
        if !(1..=19).contains(&m.digits) {
            return Err(bad());
        }
        Ok(())
    }
    fn set_pattern(&mut self, pattern: Pattern, win: &mut Window, cx: &mut Context<Self>) {
        let focused = self.focus_handle.contains_focused(win, cx);
        self.pattern = pattern;
        self.manual = None;
        self.inputs = Self::inputs(self.pattern.inputs(self.text(7, cx)), win, cx);
        self.recalculate(cx);
        if focused {
            self.focus(win, cx);
        }
    }
    fn recalculate(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        let revision = self.revision;
        self.snapshot = self.values(cx);
        self.loading_names = false;
        self.show_log = false;
        self.status = None;
        self.error = None;
        self.preview = Preview::default();
        self.pending = false;
        if self.manual.is_none()
            && let Err(e) = self.read_pattern(cx)
        {
            self.error = Some(e);
            cx.notify();
            return;
        }
        self.pending = true;
        let folder = self.folder.clone();
        let items = self.items.clone();
        let listing = self.listing.clone();
        let pattern = self.pattern.clone();
        let manual = self.manual.clone();
        cx.spawn(async move |owner, cx| {
            if items.len() > 512
                || pattern.masks.name.contains("[=")
                || pattern.masks.extension.contains("[=")
            {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if !owner
                    .read_with(cx, |s, _| s.revision == revision)
                    .unwrap_or(false)
                {
                    return;
                }
            }
            let plan = cx
                .background_spawn(async move {
                    preview(&folder, &items, &listing, &pattern, manual.as_deref())
                })
                .await;
            let _ = owner.update(cx, |s, cx| {
                if revision != s.revision {
                    return;
                }
                s.pending = false;
                match plan {
                    Ok(view) => s.preview = view,
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn ready(&self) -> bool {
        self.blocked.is_none()
            && !self.busy
            && !self.pending
            && !self.loading_names
            && self.preview.conflicts == 0
            && self.preview.changed > 0
    }

    fn execute(&mut self, undo: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.blocked.is_some() || self.busy || self.loading_names || (!undo && !self.ready()) {
            return;
        }
        let Some(source) = self.source.upgrade() else {
            return self.disconnect(cx);
        };
        if source.is_remote()
            && self.pane.upgrade().is_none_or(|p| {
                let p = p.read(cx);
                p.search_offline || !Arc::ptr_eq(&p.folder.source, &source)
            })
        {
            return self.disconnect(cx);
        }
        let (items, names, expected) = if undo {
            let Some(record) = self.undo.last() else {
                return;
            };
            (
                record.entries.clone(),
                record.before.clone(),
                Some(record.identities.clone()),
            )
        } else {
            if self.manual.is_none() && !self.current(cx) {
                self.recalculate(cx);
                return;
            }
            let values = self.values(cx);
            for (list, value) in self.history.iter_mut().zip(values) {
                if !value.is_empty() {
                    list.retain(|v| *v != value);
                    list.insert(0, value);
                    list.truncate(20);
                }
            }
            (self.items.clone(), self.preview.names.clone(), None)
        };
        self.busy = true;
        self.pending = false;
        self.revision += 1;
        self.error = None;
        self.show_log = false;
        cx.notify();
        let folder = Location {
            source,
            path: self.folder.path.clone(),
        };
        let target = folder.clone();
        let job = cx.background_spawn(async move {
            let result = ops::run(&folder, &items, &names, expected.as_deref());
            (items, result)
        });
        cx.spawn_in(win, async move |owner, cx| {
            let (items, result) = job.await;
            let _ = owner.update_in(cx, |s, win, cx| {
                s.busy = false;
                match result {
                    Ok(ops::Outcome {
                        entries: next,
                        identities,
                    }) => {
                        let count = items
                            .iter()
                            .zip(&next)
                            .filter(|(a, b)| a.path != b.path)
                            .count();
                        let title = label(if undo { "batch.undone" } else { "batch.done" });
                        s.log.push(format!("{title} · {count}"));
                        for (a, b) in items.iter().zip(&next).filter(|(a, b)| a.path != b.path) {
                            s.log.push(format!("{} → {}", filename(a), filename(b)));
                        }
                        let affected: HashSet<_> = items.iter().map(|e| &e.path).collect();
                        let listing = Arc::make_mut(&mut s.listing);
                        listing.retain(|e| !affected.contains(&e.path));
                        listing.extend(next.iter().cloned());
                        s.items = Arc::new(next);
                        if undo {
                            s.undo.pop();
                        } else {
                            s.undo.push(Record {
                                entries: s.items.clone(),
                                identities,
                                before: items.iter().map(filename).collect(),
                            });
                        }
                        s.sorted = None;
                        s.set_pattern(Pattern::default(), win, cx);
                        s.status = Some(format!("{title} · {count}"));
                    }
                    Err(e) => {
                        let detail = e.to_string();
                        let (key, suffix) = detail.split_once(" · ").unwrap_or((&detail, ""));
                        if key == "batch.error.rollback_failed" {
                            s.blocked = Some("batch.error.rollback_failed");
                            s.show_log = true;
                        }
                        let msg = if key.starts_with("batch.") {
                            [label(key), suffix.to_owned()]
                                .into_iter()
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join(" · ")
                        } else {
                            detail
                        };
                        s.log.push(msg.clone());
                        s.error = Some(msg);
                    }
                }
                if let Some(host) = &s.host {
                    let _ = host.update(cx, |_, cx| cx.emit(PaneEvent::Renamed(target, None)));
                }
                cx.notify();
            });
        })
        .detach();
    }
}
