mod appearance;
pub use appearance::{Fill, Ink, PaneOptions, RowStyle, SelectionStyle, Weight};
mod filter;
mod navigation;
pub use navigation::Navigation;
#[cfg(test)]
mod tests;
mod usage;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
        menu::{ContextMenuExt, PopupMenuItem},
    },
    prelude::FluentBuilder,
    *,
};
use itinavis::label;
use itinavis_analysis::{Scan, size_analyzer};
use itinavis_files::{Entry, Kind, Location};
use std::{
    collections::{HashSet, VecDeque},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub enum PaneEvent {
    Activate,
    Selection,
    OpenFile,
    Rename,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Parent,
    Entry(usize),
}

pub struct FilePane {
    folder: Location,
    side: navigation::Side,
    entries: Vec<Entry>,
    hidden: Vec<Entry>,
    mask: SharedString,
    masks: VecDeque<SharedString>,
    selected: Option<Row>,
    active: bool,
    scroll: UniformListScrollHandle,
    error: Option<String>,
    load: Option<Load>,
    marked: HashSet<PathBuf>,
    options: PaneOptions,
    sort_size: bool,
    reverse: bool,
    scan: Option<SizeJob>,
    map: Option<usage::SizeMap>,
    partial: Option<usage::PartialScan>,
    history: VecDeque<Visit>,
    history_ix: usize,
    report: Option<String>,
    search: Option<(String, Option<u64>)>,
}

struct SizeJob {
    path: PathBuf,
    breakdown: bool,
    scan: Scan,
    _ticker: Task<()>,
}

#[derive(Clone)]
struct Visit {
    path: PathBuf,
    cursor: Option<PathBuf>,
}

struct Load {
    _task: Task<()>,
    history_ix: Option<usize>,
}

impl Drop for SizeJob {
    fn drop(&mut self) {
        self.scan.cancel();
    }
}

pub fn format_size(bytes: u64, exact: bool) -> String {
    if exact || bytes < 1024 {
        return format!("{bytes} {}", label("unit"));
    }
    let mut value = bytes as f64;
    for unit in ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"] {
        value /= 1024.;
        if value < 1024. {
            return format!("{} {unit}", decimal(value));
        }
    }
    bytes.to_string()
}

fn decimal(value: f64) -> String {
    let number = format!("{value:.1}");
    if gpui_kit::component::locale().starts_with("ru") {
        number.replace('.', ",")
    } else {
        number
    }
}

impl EventEmitter<PaneEvent> for FilePane {}

impl FilePane {
    pub fn new(folder: Location, options: PaneOptions, cx: &mut Context<Self>) -> Self {
        let mut pane = Self {
            folder,
            side: navigation::Side::default(),
            entries: Vec::new(),
            hidden: Vec::new(),
            mask: SharedString::default(),
            masks: VecDeque::new(),
            selected: None,
            active: true,
            scroll: Default::default(),
            error: None,
            load: None,
            options,
            marked: Default::default(),
            sort_size: false,
            reverse: false,
            scan: None,
            map: None,
            partial: None,
            history: VecDeque::new(),
            history_ix: 0,
            report: None,
            search: None,
        };
        pane.reload(cx);
        pane
    }

    pub fn folder(&self) -> &Location {
        &self.folder
    }

    pub fn set_options(&mut self, options: PaneOptions, cx: &mut Context<Self>) {
        let refilter = self.options.show_hidden != options.show_hidden
            || self.options.show_system != options.show_system;
        self.options = options;
        if refilter {
            self.side.filter_columns(&self.mask, self.options);
            self.refilter(self.current().map(|e| e.path.clone()), cx);
            self.reveal_tree(true);
        } else {
            cx.notify();
        }
    }

    /// Keep a visible cursor in inactive panes without making them the operation source.
    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.active != active {
            self.active = active;
            cx.notify();
        }
    }

    pub fn ready(&self) -> bool {
        self.load.is_none() && !self.history.is_empty()
    }

    pub fn current(&self) -> Option<&Entry> {
        let Row::Entry(ix) = self.selected? else {
            return None;
        };
        self.entries.get(ix)
    }

    pub fn on_parent(&self) -> bool {
        self.selected == Some(Row::Parent)
    }
    /// Creating in an empty listing still targets the current folder.
    pub fn can_create(&self) -> bool {
        self.ready() && (!self.on_parent() || self.entries.is_empty() || !self.marked.is_empty())
    }
    pub fn has_selection(&self) -> bool {
        self.ready()
            && (!self.marked.is_empty()
                || (!self.nested_map_selection()
                    && self.current().is_some_and(|e| e.kind != Kind::Other)))
    }
    pub fn can_move(&self) -> bool {
        if self.marked.is_empty() {
            return self.ready()
                && !self.nested_map_selection()
                && self.selected_file_path().is_some();
        }
        self.ready()
            && self.marked.len() == 1
            && self
                .entries
                .iter()
                .any(|e| e.kind == Kind::File && self.marked.contains(&e.path))
    }
    pub fn has_single_selection(&self) -> bool {
        self.has_selection() && self.marked.len() <= 1
    }
    pub fn selected_items(&self) -> Vec<Entry> {
        if !self.has_selection() {
            return Vec::new();
        }
        if self.marked.is_empty() {
            return self.current().cloned().into_iter().collect();
        }
        self.entries
            .iter()
            .filter(|e| self.marked.contains(&e.path))
            .cloned()
            .collect()
    }
    pub fn mark(&mut self, cx: &mut Context<Self>) {
        if self.nested_map_selection() {
            return;
        }
        if let Some(Row::Entry(i)) = self.selected {
            if self.entries[i].kind == Kind::Other {
                return;
            }
            let path = &self.entries[i].path;
            if !self.marked.remove(path) {
                self.marked.insert(path.clone());
            }
            cx.emit(PaneEvent::Selection);
            cx.notify();
        }
    }
    pub fn mark_all(&mut self, cx: &mut Context<Self>) {
        if self.marked.is_empty() {
            self.marked.extend(
                self.entries
                    .iter()
                    .filter(|e| e.kind != Kind::Other)
                    .map(|e| e.path.clone()),
            );
        } else {
            self.marked.clear();
        }
        cx.emit(PaneEvent::Selection);
        cx.notify();
    }
    pub fn go_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.navigate(path, None, cx);
    }

    pub fn find(&mut self, name: String, min_bytes: Option<u64>, cx: &mut Context<Self>) {
        self.search = Some((name.trim().to_lowercase(), min_bytes));
        self.find_next(cx);
    }

    pub fn find_next(&mut self, cx: &mut Context<Self>) {
        let Some((name, min_bytes)) = &self.search else {
            return;
        };
        let start = match self.selected {
            Some(Row::Entry(i)) => i + 1,
            _ => 0,
        }
        .min(self.entries.len());
        let next = (start..self.entries.len()).chain(0..start).find(|i| {
            let entry = &self.entries[*i];
            min_bytes.is_none_or(|min| entry.size.is_some_and(|size| size >= min))
                && entry
                    .path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().to_lowercase().contains(name))
        });
        if let Some(i) = next {
            self.report = None;
            self.select(i, cx);
        } else {
            self.report = Some(label("no_match"));
            cx.notify();
        }
    }

    fn order(&mut self) {
        use std::cmp::Reverse;

        if self.sort_size {
            if self.reverse {
                self.entries
                    .sort_by_key(|e| (e.kind, e.size.is_none(), e.size));
            } else {
                self.entries.sort_by_key(|e| (e.kind, Reverse(e.size)));
            }
        } else {
            let name = |e: &Entry| {
                e.path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
            };
            if self.reverse {
                self.entries
                    .sort_by_cached_key(|e| (e.kind, Reverse(name(e))));
            } else {
                self.entries.sort_by_cached_key(|e| (e.kind, name(e)));
            }
        }
    }
    pub fn sort(&mut self, by_size: bool, cx: &mut Context<Self>) {
        let path = self.current().map(|e| e.path.clone());
        self.reverse = self.sort_size == by_size && !self.reverse;
        self.sort_size = by_size;
        self.order();
        if let Some(i) = self
            .entries
            .iter()
            .position(|e| Some(&e.path) == path.as_ref())
        {
            self.set_cursor(Row::Entry(i), cx);
        }
        cx.notify();
    }

    pub fn measure(&mut self, cx: &mut Context<Self>) {
        if self.on_parent() || self.nested_map_selection() {
            return;
        }
        self.measure_or_cancel(cx);
    }

    fn measure_or_cancel(&mut self, cx: &mut Context<Self>) {
        if self.scan.take().is_some() {
            cx.notify();
            return;
        }
        let Some(entry) = self.current() else {
            return;
        };
        if entry.kind != Kind::Folder {
            self.mark(cx);
            return;
        }
        let location = self.folder.at(entry.path.clone());
        self.start_scan(location, false, cx);
    }

    pub fn map_open(&self) -> bool {
        self.map.is_some() || self.scan.as_ref().is_some_and(|job| job.breakdown)
    }

    pub fn toggle_map(&mut self, cx: &mut Context<Self>) {
        if self.map_open() {
            let nested = self.nested_map_selection();
            self.scan = None;
            self.map = None;
            if nested {
                cx.emit(PaneEvent::Selection);
            }
            cx.notify();
        } else if self.ready() {
            self.start_scan(self.folder.clone(), true, cx);
        }
    }

    fn start_scan(&mut self, location: Location, breakdown: bool, cx: &mut Context<Self>) {
        self.map = None;
        self.partial = None;
        let path = location.path.clone();
        let scan = Scan::default();
        let worker = scan.clone();
        let job = cx.background_spawn(async move {
            let analyzer = size_analyzer();
            if breakdown {
                analyzer.breakdown(&location, &worker)
            } else {
                analyzer.analyze(&location, &worker)
            }
        });
        let ticker = cx.spawn(async move |pane, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                if pane.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        self.report = None;
        self.scan = Some(SizeJob {
            path,
            breakdown,
            scan: scan.clone(),
            _ticker: ticker,
        });
        cx.spawn(async move |pane, cx| {
            let result = job.await;
            let _ = pane.update(cx, |p, cx| {
                if scan.is_cancelled() {
                    return;
                }
                let Some(job) = p.scan.take() else {
                    return;
                };
                match result {
                    Ok(mut r) => {
                        if r.progress.skipped > 0 {
                            p.partial = Some(usage::PartialScan::new(&job.path, &mut r));
                        }
                        let selected = p.current().map(|e| e.path.clone());
                        if job.breakdown {
                            for item in p.entries.iter_mut().chain(&mut p.hidden) {
                                if item.kind == Kind::Folder {
                                    item.size = item
                                        .path
                                        .file_name()
                                        .and_then(|name| r.sizes.get(name).copied());
                                }
                            }
                            p.map = Some(usage::SizeMap::new(&p.entries, r, p.options));
                        } else if let Some(item) = p
                            .entries
                            .iter_mut()
                            .chain(&mut p.hidden)
                            .find(|e| e.path == job.path)
                        {
                            item.size = Some(r.progress.bytes);
                        }
                        if p.sort_size {
                            p.order();
                            if let Some(i) = p
                                .entries
                                .iter()
                                .position(|e| Some(&e.path) == selected.as_ref())
                            {
                                p.set_cursor(Row::Entry(i), cx);
                            }
                        }
                    }
                    Err(e) => p.report = Some(format!("{} · {e}", label("failed"))),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn selected_file(&self) -> Option<Location> {
        Some(self.folder.at(self.selected_file_path()?.to_owned()))
    }

    pub fn selected_file_path(&self) -> Option<&Path> {
        if self.nested_map_selection() {
            return None;
        }
        let entry = self.current()?;
        (entry.kind == Kind::File).then_some(entry.path.as_path())
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.refresh(self.current().map(|e| e.path.clone()), cx);
    }

    /// Refresh the current folder and focus a newly created or renamed entry if visible.
    pub fn reload_selecting(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.refresh(Some(path), cx);
    }

    fn refresh(&mut self, cursor: Option<PathBuf>, cx: &mut Context<Self>) {
        // A transfer finishing in this folder must not supersede a pending navigation.
        if self
            .load
            .as_ref()
            .is_some_and(|job| job.history_ix != Some(self.history_ix))
        {
            return;
        }
        self.navigate(self.folder.path.clone(), cursor, cx);
    }

    fn navigate(&mut self, path: PathBuf, cursor: Option<PathBuf>, cx: &mut Context<Self>) {
        let ix = (!self.history.is_empty() && path == self.folder.path).then_some(self.history_ix);
        self.load_directory(Visit { path, cursor }, ix, cx);
    }

    fn history_target(&self, forward: bool) -> Option<usize> {
        let ix = self
            .load
            .as_ref()
            .and_then(|job| job.history_ix)
            .unwrap_or(self.history_ix);
        let next = ix.checked_add_signed(if forward { 1 } else { -1 })?;
        (next < self.history.len()).then_some(next)
    }

    pub fn history(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(ix) = self.history_target(forward) {
            if ix == self.history_ix {
                self.load = None;
                cx.emit(PaneEvent::Selection);
                cx.notify();
            } else {
                self.load_directory(self.history[ix].clone(), Some(ix), cx);
            }
        }
    }

    fn accept_listing(
        &mut self,
        target: Visit,
        ix: Option<usize>,
        entries: Vec<Entry>,
        cx: &mut Context<Self>,
    ) {
        // A descent in columns mode moves the current entries into a side column.
        let cursor = self.current().map(|e| e.path.clone());
        self.prepare_columns(&target.path);
        if ix != Some(self.history_ix) {
            if let Some(current) = self.history.get_mut(self.history_ix) {
                current.cursor = cursor;
            }
            self.marked.clear();
            // Start on [..] unless the visit restores a particular item below.
            self.selected = target.path.parent().map(|_| Row::Parent);
            self.folder.path = target.path;
            self.history_ix = if let Some(ix) = ix {
                ix
            } else {
                self.history.truncate(self.history_ix + 1);
                self.history.push_back(Visit {
                    path: self.folder.path.clone(),
                    cursor: None,
                });
                if self.history.len() > 128 {
                    self.history.pop_front();
                }
                self.history.len() - 1
            };
        }
        self.scan = None;
        self.map = None;
        self.partial = None;
        self.report = None;
        self.entries = entries;
        self.hidden.clear();
        self.refilter(target.cursor, cx);
        self.reveal_tree(false);
    }

    fn load_directory(&mut self, target: Visit, history_ix: Option<usize>, cx: &mut Context<Self>) {
        self.error = None;
        if let Some(entries) = self.side.take_child(&target.path) {
            self.load = None;
            self.accept_listing(target, history_ix, entries, cx);
            return;
        }
        cx.emit(PaneEvent::Selection);
        let source = self.folder.source.clone();
        let job = cx.background_spawn(async move {
            let result = source.list(&target.path);
            (target, result)
        });
        // Replacing this foreground task cancels delivery even if LIST is still running.
        let task = cx.spawn(async move |pane, cx| {
            let (target, result) = job.await;
            let _ = pane.update(cx, |pane, cx| {
                pane.load = None;
                match result {
                    Ok(entries) => pane.accept_listing(target, history_ix, entries, cx),
                    Err(error) => {
                        pane.error = Some(format!("{} · {error}", pane.path_label(&target.path)));
                        cx.emit(PaneEvent::Selection);
                        cx.notify();
                    }
                }
            });
        });
        self.load = Some(Load {
            _task: task,
            history_ix,
        });
        cx.notify();
    }

    pub fn parent(&mut self, cx: &mut Context<Self>) {
        if let Some(parent) = self.folder.path.parent() {
            self.navigate(parent.to_owned(), Some(self.folder.path.clone()), cx);
        }
    }

    fn root(&mut self, cx: &mut Context<Self>) {
        if let Some(root) = self.folder.path.ancestors().last()
            && root != self.folder.path
        {
            self.navigate(root.to_owned(), None, cx);
        }
    }

    fn has_parent_row(&self) -> bool {
        !self.history.is_empty()
            && (self.folder.path.parent().is_some() || self.options.parent_at_root)
    }

    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        self.choose(Row::Entry(i), cx);
    }

    fn choose(&mut self, row: Row, cx: &mut Context<Self>) {
        let nested = self.nested_map_selection();
        if let Some(map) = self.map.as_mut() {
            map.clear_selection();
        }
        if nested && self.selected == Some(row) {
            cx.emit(PaneEvent::Selection);
        }
        self.set_cursor(row, cx);
    }

    fn set_cursor(&mut self, row: Row, cx: &mut Context<Self>) {
        if self.selected.replace(row) != Some(row) {
            self.preview_folder(cx);
            cx.emit(PaneEvent::Selection);
        }
        self.scroll_to_cursor();
        cx.notify();
    }

    fn scroll_to_cursor(&self) {
        let ix = match self.selected {
            Some(Row::Entry(i)) => i + usize::from(self.has_parent_row()),
            _ => 0,
        };
        self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
    }

    pub fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let offset = usize::from(self.folder.path.parent().is_some());
        let count = self.entries.len() + offset;
        if count == 0 {
            return;
        }
        let position = match self.selected {
            Some(Row::Entry(i)) => i + offset,
            _ => 0,
        };
        let target = position.saturating_add_signed(delta).min(count - 1);
        self.choose(
            target.checked_sub(offset).map_or(Row::Parent, Row::Entry),
            cx,
        );
        if target == 0 {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        if self.nested_map_selection() {
            self.open_selected_tile(cx);
            return;
        }
        if self.on_parent() {
            self.parent(cx);
            return;
        }
        let Some(entry) = self.current() else {
            return;
        };
        match entry.kind {
            Kind::Folder => self.navigate(entry.path.clone(), None, cx),
            Kind::File => cx.emit(PaneEvent::OpenFile),
            Kind::Other => {}
        }
    }

    fn parent_row(&self, folder: &Path, listing: bool, cx: &Context<Self>) -> AnyElement {
        let enabled = folder.parent().is_some();
        let selected = listing && self.on_parent();
        let help = label(if enabled { "up" } else { "already_root" });
        let hover = cx.theme().list_hover;
        let style = self.options.selection;
        let folder = folder.to_owned();
        style
            .row(div(), selected, false, self.active, cx)
            .id("parent-row")
            .test_support()
            .role(Role::ListBoxOption)
            .aria_selected(selected)
            .aria_label(format!("[..] · {help}"))
            .tooltip(move |win, cx| {
                gpui_kit::component::tooltip::Tooltip::new(help.clone()).build(win, cx)
            })
            .h_8()
            .when(self.options.compact, |d| d.h_6())
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .when(!enabled, |d| d.text_color(cx.theme().muted_foreground))
            .when(enabled && !selected, |d| d.hover(move |s| s.bg(hover)))
            .child(Icon::new(IconName::ArrowUp).small())
            .child(style.name("[..]".into(), selected, false, false, cx))
            .when(!enabled, |d| {
                d.child(div().text_xs().truncate().child(label("already_root")))
            })
            .when(enabled, |d| {
                d.on_click(cx.listener(move |pane, event: &ClickEvent, _, cx| {
                    cx.emit(PaneEvent::Activate);
                    if listing && pane.folder.path == folder {
                        pane.choose(Row::Parent, cx);
                        if event.click_count() == 2 {
                            pane.parent(cx);
                        }
                    } else if !listing
                        && event.click_count() == 2
                        && let Some(parent) = folder.parent()
                    {
                        pane.navigate(parent.to_owned(), Some(folder.clone()), cx);
                    }
                }))
            })
            .into_any_element()
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        range
            .filter_map(|ix| {
                let Some(i) = ix.checked_sub(usize::from(self.has_parent_row())) else {
                    return Some(self.parent_row(&self.folder.path, true, cx));
                };
                let entry = self.entries.get(i)?;
                let path = Arc::<Path>::from(entry.path.as_path());
                let selected = self.selected == Some(Row::Entry(i));
                let marked = self.marked.contains(&entry.path);
                let measuring = self.scan.as_ref().filter(|job| job.path == entry.path);
                let folder = entry.kind == Kind::Folder;
                let name = self.options.name(&path, folder);
                let style = self.options.selection;
                let context_path = path.clone();
                let owner = cx.weak_entity();
                let hover = cx.theme().list_hover;
                Some(
                    style
                        .row(div(), selected, marked, self.active, cx)
                        .id(path.clone())
                        .test_support()
                        .w_full()
                        .role(Role::ListBoxOption)
                        .aria_selected(marked || selected)
                        .aria_label(name.clone())
                        .when(self.options.compact, |d| d.h_6())
                        .when(!self.options.compact, |d| d.h_8())
                        .px_3()
                        .flex()
                        .gap_2()
                        .items_center()
                        .when(!selected, |d| d.hover(move |s| s.bg(hover)))
                        .child(style.icon(folder, entry.hidden, marked, cx))
                        .child(style.name(name, selected, marked, entry.hidden, cx))
                        .when_some(measuring, |d, job| {
                            d.child(format!(
                                "… {}",
                                format_size(job.scan.progress().bytes, self.options.exact_bytes)
                            ))
                        })
                        .when_some(entry.size.filter(|_| measuring.is_none()), |d, size| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format_size(size, self.options.exact_bytes)),
                            )
                        })
                        .when(folder && self.navigation() == Navigation::Columns, |d| {
                            d.child(Icon::new(assets::IconName::ChevronRight).small())
                        })
                        .on_click(cx.listener(move |pane, event: &ClickEvent, _, cx| {
                            if pane.entries.get(i).is_none_or(|e| e.path != *path) {
                                return;
                            }
                            cx.emit(PaneEvent::Activate);
                            pane.select(i, cx);
                            if event.modifiers().control {
                                pane.mark(cx);
                            }
                            if event.click_count() == 2 {
                                pane.open(cx);
                            }
                        }))
                        .context_menu(move |menu, _, cx| {
                            let path = context_path.clone();
                            let rename = owner
                                .update(cx, |p, cx| {
                                    if p.entries.get(i).is_none_or(|e| e.path != *path) {
                                        return false;
                                    }
                                    cx.emit(PaneEvent::Activate);
                                    p.select(i, cx);
                                    p.has_single_selection()
                                        && (p.marked.is_empty() || p.marked.contains(path.as_ref()))
                                })
                                .unwrap_or(false);
                            let pane = owner.clone();
                            let refresh = owner.clone();
                            menu.item(
                                PopupMenuItem::new(format!("{}    F2", label("rename_entry")))
                                    .disabled(!rename)
                                    .on_click(move |_, _, cx| {
                                        let _ = pane.update(cx, |p, cx| {
                                            if p.has_single_selection()
                                                && p.selected_items()
                                                    .first()
                                                    .is_some_and(|e| e.path == *path)
                                            {
                                                cx.emit(PaneEvent::Rename);
                                            }
                                        });
                                    }),
                            )
                            .item(
                                PopupMenuItem::new(format!("{}    Ctrl+R", label("refresh")))
                                    .on_click(move |_, _, cx| {
                                        let _ = refresh.update(cx, FilePane::reload);
                                    }),
                            )
                        })
                        .into_any_element(),
                )
            })
            .collect()
    }
}

impl FilePane {
    fn listing(&self, cx: &Context<Self>) -> Div {
        let path = self.path_label(&self.folder.path);
        let message = if self.history.is_empty() && self.load.is_some() {
            Some(label("loading"))
        } else if self.entries.is_empty() && !self.hidden.is_empty() {
            Some(label("no_match"))
        } else if self.entries.is_empty() && self.error.is_none() {
            Some(label("empty"))
        } else {
            None
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .px_3()
                    .py_1()
                    .bg(cx.theme().list_head)
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .children([("name", false), ("size", true)].map(|(key, size)| {
                        let arrow = if self.sort_size != size {
                            ""
                        } else if size != self.reverse {
                            " ↓"
                        } else {
                            " ↑"
                        };
                        Button::new(key)
                            .ghost()
                            .small()
                            .label(format!("{}{arrow}", label(key)))
                            .on_click(cx.listener(move |pane, _, _, cx| pane.sort(size, cx)))
                    })),
            )
            .when(message.is_some() && self.has_parent_row(), |d| {
                d.child(self.parent_row(&self.folder.path, true, cx))
            })
            .child(if let Some(message) = message {
                div()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .text_color(cx.theme().muted_foreground)
                    .child(message)
                    .into_any_element()
            } else {
                div()
                    .id("entries")
                    .role(Role::ListBox)
                    .aria_label(path)
                    .flex_1()
                    .min_h_0()
                    .child(
                        uniform_list(
                            "files",
                            self.entries.len() + usize::from(self.has_parent_row()),
                            cx.processor(Self::rows),
                        )
                        .track_scroll(&self.scroll)
                        .size_full(),
                    )
                    .into_any_element()
            })
    }
}

impl Render for FilePane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.path_label(&self.folder.path);
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .bg(cx.theme().background)
            .text_sm()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(PaneEvent::Activate)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_2()
                    .gap_1()
                    .h_10()
                    .flex_shrink_0()
                    .children(
                        [
                            ("back", IconName::ArrowLeft, false),
                            ("forward", IconName::ArrowRight, true),
                        ]
                        .map(|(key, icon, forward)| {
                            Button::new(key)
                                .ghost()
                                .small()
                                .icon(icon)
                                .tooltip(label(key))
                                .accessibility_label(label(key))
                                .disabled(self.history_target(forward).is_none())
                                .on_click(cx.listener(move |pane, _, _, cx| {
                                    cx.emit(PaneEvent::Activate);
                                    pane.history(forward, cx);
                                }))
                        }),
                    )
                    .child(
                        Button::new("root")
                            .ghost()
                            .small()
                            .label(if self.folder.source.is_remote() || !cfg!(windows) {
                                "/"
                            } else {
                                "\\"
                            })
                            .accessibility_label(label("root"))
                            .tooltip(label("root"))
                            .disabled(self.folder.path.parent().is_none())
                            .on_click(cx.listener(|p, _, _, cx| {
                                cx.emit(PaneEvent::Activate);
                                p.root(cx);
                            })),
                    )
                    .child(
                        Button::new("parent")
                            .ghost()
                            .small()
                            .label("..")
                            .tooltip(format!("{}  Backspace", label("up")))
                            .accessibility_label(label("up"))
                            .disabled(self.folder.path.parent().is_none())
                            .on_click(cx.listener(|p, _, _, cx| {
                                cx.emit(PaneEvent::Activate);
                                p.parent(cx);
                            })),
                    )
                    .child(
                        div()
                            .id("current-path")
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(path.clone())
                            .tooltip(move |win, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(path.clone())
                                    .build(win, cx)
                            }),
                    )
                    .child(
                        Button::new("filter")
                            .ghost()
                            .small()
                            .icon(assets::IconName::Funnel)
                            .tooltip(format!("{}  Ctrl+F12", label("filter")))
                            .accessibility_label(label("filter"))
                            .toggled(!self.mask.is_empty())
                            .on_click(cx.listener(|pane, _, win, cx| {
                                cx.emit(PaneEvent::Activate);
                                pane.filter_dialog(win, cx);
                            })),
                    )
                    .child(
                        Button::new("size-map")
                            .ghost()
                            .small()
                            .icon(assets::IconName::ChartPie)
                            .tooltip(format!("{}  Ctrl+Shift+S", label("size_map")))
                            .accessibility_label(label("size_map"))
                            .disabled(!self.ready())
                            .toggled(self.map_open())
                            .on_click(cx.listener(|pane, _, _, cx| {
                                cx.emit(PaneEvent::Activate);
                                pane.toggle_map(cx);
                            })),
                    )
                    .child(
                        Button::new("refresh")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .loading(self.load.is_some())
                            .tooltip(format!("{}  Ctrl+R", label("refresh")))
                            .accessibility_label(label("refresh"))
                            .on_click(cx.listener(|p, _, _, cx| {
                                cx.emit(PaneEvent::Activate);
                                p.reload(cx);
                            })),
                    ),
            )
            .when_some(self.error.as_ref(), |d, error| {
                let message = format!("{} · {error}", label("failed"));
                d.child(
                    div()
                        .id("listing-error")
                        .role(Role::Alert)
                        .aria_label(message.clone())
                        .px_3()
                        .py_1()
                        .text_color(cx.theme().danger)
                        .truncate()
                        .child(message.clone())
                        .tooltip(move |win, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(message.clone())
                                .build(win, cx)
                        }),
                )
            })
            .when(!self.mask.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .bg(cx.theme().muted)
                        .child(div().flex_1().min_w_0().truncate().child(self.mask.clone()))
                        .child(
                            Button::new("clear-filter")
                                .ghost()
                                .small()
                                .icon(IconName::Close)
                                .label(label("clear_filter"))
                                .tooltip("Ctrl+F10")
                                .on_click(cx.listener(|p, _, _, cx| p.clear_filter(cx))),
                        ),
                )
            })
            .child(self.navigation_view(cx))
            .when_some(self.map.as_ref(), |d, map| d.child(map.render(self, cx)))
            .child(
                div()
                    .px_3()
                    .py_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .text_color(cx.theme().muted_foreground)
                    .text_xs()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(format!("{} · {}", label("items"), self.entries.len()))
                    .when(!self.marked.is_empty(), |d| {
                        d.child(format!("{} · {}", label("marked"), self.marked.len()))
                    })
                    .when_some(self.scan.as_ref(), |d, job| {
                        d.child(format!(
                            "{} · {}",
                            label("scanning"),
                            job.scan.progress().files
                        ))
                        .child(
                            Button::new("stop-scan")
                                .small()
                                .ghost()
                                .label(label("cancel"))
                                .on_click(cx.listener(|pane, _, _, cx| pane.measure_or_cancel(cx))),
                        )
                    })
                    .when_some(self.partial.as_ref(), |d, partial| {
                        d.child(partial.button(cx))
                    })
                    .when_some(self.report.clone(), |d, r| {
                        d.child(div().flex_1().min_w_0().truncate().child(r))
                    }),
            )
    }
}
