#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod settings;
mod transfer;

use gpui_kit::{
    base::{h_resizable, resizable_panel, v_resizable},
    component::{
        ActiveTheme, Disableable, IconName, Selectable, Sizable,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder,
    *,
};
use itinavis::{Axis as SplitAxis, Layout, PaneId, label};
use itinavis_files::{LocalFiles, Location};
use itinavis_files_ui::{FilePane, PaneEvent};
use itinavis_viewer::Viewer;
use itinavis_viewer_ui::PreviewPane;
use settings::Settings;
use std::{collections::BTreeMap, sync::Arc};

struct FileSlot {
    pane: Entity<FilePane>,
    _events: Subscription,
}

struct QuickView {
    source: PaneId,
    target: PaneId,
    temporary: bool,
    pane: Entity<PreviewPane>,
}

struct Workspace {
    layout: Layout,
    files: BTreeMap<PaneId, FileSlot>,
    active: PaneId,
    next_id: PaneId,
    preview: Option<QuickView>,
    viewer: Arc<Viewer>,
    focus: FocusHandle,
    settings: Settings,
    settings_error: Option<String>,
    transfer: transfer::Transfer,
}

impl Workspace {
    fn new(folder: Location, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = Settings::read();
        gpui_kit::component::set_locale(settings.language);
        settings.appearance.apply(window, cx);
        cx.observe_window_appearance(window, |workspace, window, cx| {
            workspace.settings.appearance.apply(window, cx);
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut workspace = Self {
            layout: Layout::Pane(0),
            files: BTreeMap::new(),
            active: 0,
            next_id: 1,
            preview: None,
            viewer: Arc::new(Viewer::default()),
            focus,
            settings,
            settings_error: None,
            transfer: Default::default(),
        };
        workspace.add_files(0, folder.clone(), cx);
        let second = workspace.split_leaf(0, SplitAxis::Columns);
        workspace.add_files(second, folder, cx);
        workspace
    }

    fn add_files(&mut self, id: PaneId, folder: Location, cx: &mut Context<Self>) {
        let pane = cx.new(|cx| FilePane::new(folder, cx));
        let events = cx.subscribe(&pane, move |workspace, pane, event, cx| match event {
            PaneEvent::Activate => {
                workspace.active = id;
                cx.notify();
            }
            PaneEvent::Selection => {
                cx.notify();
                if let Some(link) = &workspace.preview
                    && link.source == id
                {
                    let selected = pane.read(cx).selected_file();
                    link.pane.update(cx, |p, cx| p.show(selected, cx));
                }
            }
            PaneEvent::OpenFile => {
                workspace.active = id;
                if workspace
                    .preview
                    .as_ref()
                    .is_none_or(|link| link.source != id)
                {
                    workspace.toggle_preview(cx);
                }
            }
        });
        self.files.insert(
            id,
            FileSlot {
                pane,
                _events: events,
            },
        );
    }

    fn split_leaf(&mut self, id: PaneId, axis: SplitAxis) -> PaneId {
        let new_id = self.next_id;
        self.next_id += 1;
        self.layout.split(id, new_id, axis);
        new_id
    }

    fn dismiss_preview(&mut self) -> Option<PaneId> {
        let link = self.preview.take()?;
        if link.temporary {
            self.layout.close(link.target);
        }
        Some(link.source)
    }

    fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        if self.dismiss_preview() == Some(self.active) {
            cx.notify();
            return;
        }
        let source = self.active;
        let neighbor = self.layout.neighbor(source);
        let target = neighbor.unwrap_or_else(|| self.split_leaf(source, SplitAxis::Columns));
        let selected = self.files[&source].pane.read(cx).selected_file();
        let pane = cx.new(|cx| {
            let mut pane = PreviewPane::new(self.viewer.clone());
            pane.show(selected, cx);
            pane
        });
        self.preview = Some(QuickView {
            source,
            target,
            temporary: neighbor.is_none(),
            pane,
        });
        cx.notify();
    }

    fn split(&mut self, axis: SplitAxis, cx: &mut Context<Self>) {
        self.dismiss_preview();
        let folder = self.files[&self.active].pane.read(cx).folder().clone();
        let id = self.split_leaf(self.active, axis);
        self.add_files(id, folder, cx);
        self.active = id;
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.dismiss_preview();
        if let Some(next) = self.layout.neighbor(self.active) {
            self.layout.close(self.active);
            self.files.remove(&self.active);
            self.active = next;
        }
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        if key.modifiers.control && !key.modifiers.alt && !key.modifiers.shift && key.key == "q" {
            self.toggle_preview(cx);
        } else if key.modifiers == Modifiers::default() {
            let pane = &self.files[&self.active].pane;
            match key.key.as_str() {
                "up" => pane.update(cx, |p, cx| p.step(-1, cx)),
                "down" => pane.update(cx, |p, cx| p.step(1, cx)),
                "enter" => pane.update(cx, |p, cx| p.open(cx)),
                "backspace" => pane.update(cx, |p, cx| p.parent(cx)),
                "f5" => pane.update(cx, |p, cx| p.reload(cx)),
                "f7" => self.copy_file(cx),
                "f6" => {
                    let visible =
                        |id: &&PaneId| self.preview.as_ref().is_none_or(|v| v.target != **id);
                    if let Some(next) = self
                        .files
                        .keys()
                        .filter(visible)
                        .find(|id| **id > self.active)
                        .or_else(|| self.files.keys().find(visible))
                    {
                        self.active = *next;
                    }
                    cx.notify();
                }
                "escape" if self.preview.is_some() => {
                    self.dismiss_preview();
                    cx.notify();
                }
                _ => return,
            }
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn layout_view(&self, layout: &Layout, cx: &Context<Self>) -> AnyElement {
        match layout {
            Layout::Split { axis, children } => {
                let id = ("split", children[1].first());
                let group = match axis {
                    SplitAxis::Columns => h_resizable(id),
                    SplitAxis::Rows => v_resizable(id),
                };
                group
                    .children(
                        children
                            .iter()
                            .map(|child| resizable_panel().child(self.layout_view(child, cx))),
                    )
                    .into_any_element()
            }
            Layout::Pane(id) => {
                let preview = self.preview.as_ref().filter(|v| v.target == *id);
                let (title, view) = if let Some(link) = preview {
                    (label("preview"), link.pane.clone().into_any_element())
                } else {
                    (
                        label("files"),
                        self.files[id].pane.clone().into_any_element(),
                    )
                };
                let id = *id;
                div()
                    .size_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .bg(cx.theme().sidebar)
                            .border_b_2()
                            .border_color(if id == self.active {
                                cx.theme().link
                            } else {
                                cx.theme().border
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |workspace, _, window, cx| {
                                    if workspace.files.contains_key(&id)
                                        && workspace.preview.as_ref().is_none_or(|v| v.target != id)
                                    {
                                        workspace.active = id;
                                    }
                                    window.focus(&workspace.focus, cx);
                                    cx.notify();
                                }),
                            )
                            .child(title),
                    )
                    .child(div().flex_1().min_h_0().min_w_0().child(view))
                    .into_any_element()
            }
        }
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_error = self.settings.save().err().map(|e| e.to_string());
        cx.refresh_windows();
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id, icon, key| {
            Button::new(id)
                .ghost()
                .small()
                .icon(icon)
                .accessibility_label(label(key))
                .tooltip(label(key))
        };
        let active_preview = self
            .preview
            .as_ref()
            .is_some_and(|v| v.source == self.active);
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_3()
                    .h(px(46.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        button("columns", IconName::PanelLeft, "columns")
                            .on_click(cx.listener(|w, _, _, cx| w.split(SplitAxis::Columns, cx))),
                    )
                    .child(
                        button("rows", IconName::PanelBottom, "rows")
                            .on_click(cx.listener(|w, _, _, cx| w.split(SplitAxis::Rows, cx))),
                    )
                    .child(
                        button("close", IconName::Close, "close")
                            .disabled(self.files.len() == 1)
                            .on_click(cx.listener(|w, _, _, cx| w.close(cx))),
                    )
                    .child(div().h(px(18.)).mx_1().w_px().bg(cx.theme().border))
                    .child(
                        Button::new("preview")
                            .small()
                            .icon(IconName::Eye)
                            .label(label("preview"))
                            .tooltip("Ctrl+Q")
                            .selected(active_preview)
                            .toggled(active_preview)
                            .on_click(cx.listener(|w, _, _, cx| w.toggle_preview(cx))),
                    )
                    .child(
                        button("copy", IconName::Copy, "copy")
                            .disabled(self.destination(cx).is_none())
                            .on_click(cx.listener(|w, _, _, cx| w.copy_file(cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        button("language", IconName::Globe, "language")
                            .label(self.settings.language.to_uppercase())
                            .on_click(cx.listener(|w, _, _, cx| {
                                w.settings.language = if w.settings.language == "en" {
                                    "ru"
                                } else {
                                    "en"
                                };
                                gpui_kit::component::set_locale(w.settings.language);
                                w.save_settings(cx);
                            })),
                    )
                    .child(
                        button(
                            "theme",
                            if cx.theme().is_dark() {
                                IconName::Moon
                            } else {
                                IconName::Sun
                            },
                            self.settings.appearance.key(),
                        )
                        .on_click(cx.listener(|w, _, window, cx| {
                            w.settings.appearance = w.settings.appearance.next();
                            w.settings.appearance.apply(window, cx);
                            w.save_settings(cx);
                        })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.layout_view(&self.layout, cx)),
            )
            .when_some(self.settings_error.as_ref(), |d, error| {
                d.child(format!("{} · {error}", label("settings_error")))
            })
            .when_some(self.transfer.message(), |d, message| {
                d.child(div().px_3().py_1().text_sm().child(message))
            })
    }
}

fn main() {
    let path = std::env::args_os()
        .nth(1)
        .and_then(|path| std::path::absolute(path).ok())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| ".".into());
    application().with_assets(assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Itinavis".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1060.), px(700.)),
                cx,
            ))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            let folder = Location {
                source: Arc::new(LocalFiles),
                path,
            };
            cx.new(|cx| Workspace::new(folder, window, cx))
        })
        .expect("Failed to open the Itinavis window");
        cx.activate(true);
    });
}
