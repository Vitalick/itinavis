use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder,
    *,
};
use itinavis::label;
use itinavis_files::{Entry, Kind, Location};
use std::{ops::Range, path::PathBuf};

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
    loading: bool,
    error: Option<String>,
    load: Option<Task<()>>,
}

impl EventEmitter<PaneEvent> for FilePane {}

impl FilePane {
    pub fn new(folder: Location, cx: &mut Context<Self>) -> Self {
        let mut pane = Self {
            folder,
            entries: Vec::new(),
            selected: None,
            scroll: Default::default(),
            loading: false,
            error: None,
            load: None,
        };
        pane.reload(cx);
        pane
    }

    pub fn folder(&self) -> &Location {
        &self.folder
    }

    pub fn selected_file(&self) -> Option<Location> {
        let e = self.entries.get(self.selected?)?;
        (e.kind == Kind::File).then(|| self.folder.at(e.path.clone()))
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let restore = self.selected.map(|i| self.entries[i].path.clone());
        self.navigate(self.folder.path.clone(), restore, cx);
    }

    fn navigate(&mut self, path: PathBuf, restore: Option<PathBuf>, cx: &mut Context<Self>) {
        self.folder.path = path;
        self.selected = None;
        self.entries.clear();
        self.error = None;
        self.loading = true;
        cx.emit(PaneEvent::Selection);
        let folder = self.folder.clone();
        let job = cx.background_spawn(async move { folder.source.list(&folder.path) });
        // Replacing this task prevents a slower previous location from updating this pane.
        self.load = Some(cx.spawn(async move |pane, cx| {
            let result = job.await;
            let _ = pane.update(cx, |pane, cx| {
                pane.loading = false;
                match result {
                    Ok(entries) => {
                        pane.entries = entries;
                        let selected = restore
                            .and_then(|path| pane.entries.iter().position(|e| e.path == path))
                            .or_else(|| (!pane.entries.is_empty()).then_some(0));
                        if let Some(i) = selected {
                            pane.select(i, cx);
                        }
                    }
                    Err(error) => pane.error = Some(error.to_string()),
                }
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
        self.selected = Some(i);
        self.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
        cx.emit(PaneEvent::Selection);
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
                let name = entry
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let folder = entry.kind == Kind::Folder;
                let color = if folder {
                    cx.theme().link
                } else {
                    cx.theme().muted_foreground
                };
                let hover = cx.theme().list_hover;
                Some(
                    div()
                        .id(("entry", i))
                        .w_full()
                        .role(Role::ListBoxOption)
                        .aria_label(name.clone())
                        .h(px(30.))
                        .px_3()
                        .flex()
                        .gap_2()
                        .items_center()
                        .when(self.selected == Some(i), |d| d.bg(cx.theme().list_active))
                        .hover(move |s| s.bg(hover))
                        .cursor_pointer()
                        .child(
                            Icon::new(if folder {
                                IconName::Folder
                            } else {
                                IconName::File
                            })
                            .small()
                            .text_color(color),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(name))
                        .when_some(entry.size, |d, size| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{size} {}", label("unit"))),
                            )
                        })
                        .on_click(cx.listener(move |pane, event: &ClickEvent, _, cx| {
                            cx.emit(PaneEvent::Activate);
                            pane.select(i, cx);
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
        let path = self.folder.path.display().to_string();
        let message = if self.loading {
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
                    .h(px(42.))
                    .flex_shrink_0()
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
                    .child(div().flex_1().min_w_0().truncate().child(path))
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
                    .child(label("name"))
                    .child(label("size")),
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
                uniform_list("files", self.entries.len(), cx.processor(Self::rows))
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .into_any_element()
            })
            .child(
                div()
                    .px_3()
                    .py_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .text_color(cx.theme().muted_foreground)
                    .text_xs()
                    .child(format!("{} · {}", label("items"), self.entries.len())),
            )
    }
}
