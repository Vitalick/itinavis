mod usage;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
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
}

pub struct FilePane {
    folder: Location,
    entries: Vec<Entry>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    error: Option<String>,
    load: Option<Task<()>>,
    marked: HashSet<PathBuf>,
    options: PaneOptions,
    sort_size: bool,
    reverse: bool,
    scan: Option<SizeJob>,
    map: Option<usage::SizeMap>,
    back: VecDeque<Visit>,
    forward: VecDeque<Visit>,
    report: Option<String>,
    search: Option<(String, Option<u64>)>,
}

#[derive(Clone, Copy, Default)]
pub struct PaneOptions {
    pub compact: bool,
    pub show_dotfiles: bool,
    pub exact_bytes: bool,
}

struct SizeJob {
    path: PathBuf,
    breakdown: bool,
    scan: Scan,
    _ticker: Task<()>,
}

struct Visit {
    path: PathBuf,
    cursor: Option<PathBuf>,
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
            entries: Vec::new(),
            selected: None,
            scroll: Default::default(),
            error: None,
            load: None,
            options,
            marked: Default::default(),
            sort_size: false,
            reverse: false,
            scan: None,
            map: None,
            back: VecDeque::new(),
            forward: VecDeque::new(),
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
        let reload = self.options.show_dotfiles != options.show_dotfiles;
        self.options = options;
        if reload {
            self.reload(cx);
        }
        cx.notify();
    }

    pub fn ready(&self) -> bool {
        self.load.is_none() && self.error.is_none()
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entries.get(self.selected?)
    }
    pub fn has_selection(&self) -> bool {
        !self.marked.is_empty() || self.current().is_some_and(|e| e.kind != Kind::Other)
    }
    pub fn can_move(&self) -> bool {
        if self.marked.is_empty() {
            return self.selected_file_path().is_some();
        }
        self.marked.len() == 1
            && self
                .entries
                .iter()
                .any(|e| e.kind == Kind::File && self.marked.contains(&e.path))
    }
    pub fn can_delete(&self) -> bool {
        self.has_selection() && self.marked.len() <= 1
    }
    pub fn selected_items(&self) -> Vec<Entry> {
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
        if let Some(i) = self.selected {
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
        let start = self.selected.map_or(0, |i| i + 1).min(self.entries.len());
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
        if self.sort_size {
            self.entries.sort_by_key(|e| std::cmp::Reverse(e.size));
        } else {
            self.entries.sort_by_cached_key(|e| {
                (
                    e.kind,
                    e.path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase(),
                )
            });
        }
        if self.reverse {
            self.entries.reverse();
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
            self.select(i, cx);
        }
        cx.notify();
    }

    pub fn measure(&mut self, cx: &mut Context<Self>) {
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
            self.scan = None;
            self.map = None;
            cx.notify();
        } else if self.ready() {
            self.start_scan(self.folder.clone(), true, cx);
        }
    }

    fn start_scan(&mut self, location: Location, breakdown: bool, cx: &mut Context<Self>) {
        self.map = None;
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
                    Ok(r) => {
                        let selected = p.current().map(|e| e.path.clone());
                        if job.breakdown {
                            for item in &mut p.entries {
                                if item.kind == Kind::Folder {
                                    item.size = item
                                        .path
                                        .file_name()
                                        .and_then(|name| r.sizes.get(name).copied());
                                }
                            }
                            p.map = Some(usage::SizeMap::new(&p.entries, &r));
                        } else if let Some(item) = p.entries.iter_mut().find(|e| e.path == job.path)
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
                                p.select(i, cx);
                            }
                        }
                        if r.progress.skipped > 0 {
                            p.report = Some(format!(
                                "{} · {} · {}",
                                label("partial"),
                                r.progress.skipped,
                                job.path.display()
                            ));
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
        let entry = self.entries.get(self.selected?)?;
        (entry.kind == Kind::File).then_some(entry.path.as_path())
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let restore = self.selected.map(|i| self.entries[i].path.clone());
        self.navigate(self.folder.path.clone(), restore, cx);
    }

    fn navigate(&mut self, path: PathBuf, restore: Option<PathBuf>, cx: &mut Context<Self>) {
        if path != self.folder.path {
            self.back.push_back(self.visit());
            if self.back.len() > 64 {
                self.back.pop_front();
            }
            self.forward.clear();
        }
        self.load_directory(path, restore, cx);
    }

    fn visit(&self) -> Visit {
        Visit {
            path: self.folder.path.clone(),
            cursor: self.current().map(|e| e.path.clone()),
        }
    }

    pub fn history(&mut self, forward: bool, cx: &mut Context<Self>) {
        let current = self.visit();
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        if let Some(next) = from.pop_back() {
            to.push_back(current);
            self.load_directory(next.path, next.cursor, cx);
        }
    }

    fn load_directory(&mut self, path: PathBuf, restore: Option<PathBuf>, cx: &mut Context<Self>) {
        self.scan = None;
        self.map = None;
        self.report = None;
        self.marked.clear();
        self.folder.path = path;
        self.selected = None;
        self.entries.clear();
        self.error = None;
        cx.emit(PaneEvent::Selection);
        let folder = self.folder.clone();
        let job = cx.background_spawn(async move { folder.source.list(&folder.path) });
        // Replacing this task prevents a slower previous location from updating this pane.
        self.load = Some(cx.spawn(async move |pane, cx| {
            let result = job.await;
            let _ = pane.update(cx, |pane, cx| {
                pane.load = None;
                match result {
                    Ok(mut entries) => {
                        if !pane.options.show_dotfiles {
                            entries.retain(|e| {
                                !e.path
                                    .file_name()
                                    .is_some_and(|s| s.as_encoded_bytes().starts_with(b"."))
                            });
                        }
                        pane.entries = entries;
                        if pane.sort_size || pane.reverse {
                            pane.order();
                        }
                        let selected = restore
                            .and_then(|path| pane.entries.iter().position(|e| e.path == path))
                            .or_else(|| (!pane.entries.is_empty()).then_some(0));
                        if let Some(i) = selected {
                            pane.select(i, cx);
                            return;
                        }
                    }
                    Err(error) => pane.error = Some(error.to_string()),
                }
                cx.emit(PaneEvent::Selection);
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn parent(&mut self, cx: &mut Context<Self>) {
        if let Some(parent) = self.folder.path.parent() {
            self.navigate(parent.to_owned(), Some(self.folder.path.clone()), cx);
        }
    }

    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.selected.replace(i) != Some(i) {
            cx.emit(PaneEvent::Selection);
        }
        self.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            return;
        }
        let i = self
            .selected
            .unwrap_or(0)
            .saturating_add_signed(delta)
            .min(self.entries.len() - 1);
        self.select(i, cx);
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected.and_then(|i| self.entries.get(i)) else {
            return;
        };
        match entry.kind {
            Kind::Folder => self.navigate(entry.path.clone(), None, cx),
            Kind::File => cx.emit(PaneEvent::OpenFile),
            Kind::Other => {}
        }
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        range
            .filter_map(|i| {
                let entry = self.entries.get(i)?;
                let name = SharedString::from(
                    entry.path.file_name().unwrap_or_default().to_string_lossy(),
                );
                let selected = self.selected == Some(i);
                let marked = self.marked.contains(&entry.path);
                let measuring = self.scan.as_ref().filter(|job| job.path == entry.path);
                let folder = entry.kind == Kind::Folder;
                let color = if folder {
                    cx.theme().link
                } else {
                    cx.theme().muted_foreground
                };
                let hover = cx.theme().list_hover;
                Some(
                    div()
                        .id(Arc::<Path>::from(entry.path.as_path()))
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
                        .when(selected, |d| d.bg(cx.theme().list_active))
                        .when(!selected, |d| d.hover(move |s| s.bg(hover)))
                        .child(
                            Icon::new(if marked {
                                IconName::Check
                            } else if folder {
                                IconName::Folder
                            } else {
                                IconName::File
                            })
                            .small()
                            .text_color(color),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(name))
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
                        .on_click(cx.listener(move |pane, event: &ClickEvent, _, cx| {
                            cx.emit(PaneEvent::Activate);
                            pane.select(i, cx);
                            if event.modifiers().control {
                                pane.mark(cx);
                            }
                            if event.click_count() == 2 {
                                pane.open(cx);
                            }
                        }))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

impl Render for FilePane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let path = if self.folder.source.is_remote() {
            SharedString::from(self.folder.path.to_string_lossy().replace('\\', "/"))
        } else {
            SharedString::from(self.folder.path.to_string_lossy())
        };
        let message = if self.load.is_some() {
            Some(label("loading"))
        } else if let Some(error) = &self.error {
            Some(format!("{} · {error}", label("failed")))
        } else if self.entries.is_empty() {
            Some(label("empty"))
        } else {
            None
        };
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
                            ("back", IconName::ArrowLeft, false, self.back.is_empty()),
                            (
                                "forward",
                                IconName::ArrowRight,
                                true,
                                self.forward.is_empty(),
                            ),
                        ]
                        .map(|(key, icon, forward, disabled)| {
                            Button::new(key)
                                .ghost()
                                .small()
                                .icon(icon)
                                .tooltip(label(key))
                                .accessibility_label(label(key))
                                .disabled(disabled)
                                .on_click(cx.listener(move |pane, _, _, cx| {
                                    cx.emit(PaneEvent::Activate);
                                    pane.history(forward, cx);
                                }))
                        }),
                    )
                    .child(
                        Button::new("parent")
                            .ghost()
                            .small()
                            .icon(IconName::ArrowUp)
                            .tooltip(label("up"))
                            .accessibility_label(label("up"))
                            .disabled(self.folder.path.parent().is_none())
                            .on_click(cx.listener(|p, _, _, cx| {
                                cx.emit(PaneEvent::Activate);
                                p.parent(cx);
                            })),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(path.clone()))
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
                            .tooltip(label("refresh"))
                            .accessibility_label(label("refresh"))
                            .on_click(cx.listener(|p, _, _, cx| {
                                cx.emit(PaneEvent::Activate);
                                p.reload(cx);
                            })),
                    ),
            )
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
                        uniform_list("files", self.entries.len(), cx.processor(Self::rows))
                            .track_scroll(&self.scroll)
                            .size_full(),
                    )
                    .into_any_element()
            })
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
                                .on_click(cx.listener(|pane, _, _, cx| pane.measure(cx))),
                        )
                    })
                    .when_some(self.report.clone(), |d, r| {
                        d.child(div().flex_1().min_w_0().truncate().child(r))
                    }),
            )
    }
}
