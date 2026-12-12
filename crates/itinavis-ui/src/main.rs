#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod commands;
mod remote;
mod settings;
mod terminal;
#[cfg(test)]
mod tests;
mod transfer;
use gpui_kit::component::{
    WindowExt,
    dialog::DialogButtonProps,
    input::{Input, InputEvent, InputState},
};
use std::path::PathBuf;
use terminal::Shell;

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

actions!(
    itinavis,
    [
        PreviousEntry,
        NextEntry,
        OpenEntry,
        ParentFolder,
        RefreshFolder,
        CopyFile,
        NextPane,
        TogglePreview,
        Dismiss,
        SplitFiles,
        CloseFiles,
        ViewFile,
        NewFolder,
        DeleteFile,
        MoveFile,
        Mark,
        MarkAll,
        Measure,
        SizeMap,
        GoBack,
        GoForward,
        Preferences,
        Connect,
        FocusCommand,
        Operations,
        SortSize,
        SortName,
        FindEntry,
        FindNext,
        FirstItem,
        LastItem,
        OpenPath,
        EditFile
    ]
);

const WORKSPACE_CONTEXT: &str = "Workspace";

struct FileSlot {
    pane: Entity<FilePane>,
    _events: Subscription,
    shell: Option<Entity<Shell>>,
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
    transfers: transfer::Transfers,
    command: Entity<InputState>,
    notice: Option<String>,
    connecting: bool,
    expanded: bool,
    local: Location,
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
        let command = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&command, window, |w, input, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let text = input.read(cx).value().to_string();
                if w.run_command(&text, cx) {
                    input.update(cx, |field, cx| field.set_value("", window, cx));
                    window.focus(&w.focus, cx);
                }
            }
        })
        .detach();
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
            transfers: Default::default(),
            command,
            notice: None,
            connecting: false,
            expanded: false,
            local: folder.clone(),
        };
        workspace.add_files(0, folder.clone(), cx);
        if workspace.settings.dual {
            let second = workspace.split_leaf(0, SplitAxis::Columns);
            workspace.add_files(second, folder, cx);
        }
        workspace
    }

    fn add_files(&mut self, id: PaneId, folder: Location, cx: &mut Context<Self>) {
        let pane = cx.new(|cx| FilePane::new(folder, self.settings.options, cx));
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
                shell: None,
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
        let shell = self.files[&self.active].shell.clone();
        if let Some(slot) = self.files.get_mut(&id) {
            slot.shell = shell;
        }
        self.active = id;
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.dismiss_preview();
        self.expanded = false;
        if let Some(next) = self.layout.neighbor(self.active) {
            self.layout.close(self.active);
            self.files.remove(&self.active);
            self.active = next;
        }
        cx.notify();
    }

    fn next_pane(&mut self, cx: &mut Context<Self>) {
        self.expanded = false;
        let visible = |id: &&PaneId| self.preview.as_ref().is_none_or(|v| v.target != **id);
        if let Some(next) = self
            .files
            .keys()
            .filter(visible)
            .find(|id| **id > self.active)
            .or_else(|| self.files.keys().find(visible))
        {
            self.active = *next;
            cx.notify();
        }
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
                        self.files[id]
                            .shell
                            .as_ref()
                            .map(|s| s.read(cx).title.clone())
                            .unwrap_or_else(|| label("files")),
                        self.files[id].pane.clone().into_any_element(),
                    )
                };
                let id = *id;
                div()
                    .id(("pane", id))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |w, _, window, cx| {
                            if w.files.contains_key(&id)
                                && w.preview.as_ref().is_none_or(|v| v.target != id)
                            {
                                w.active = id;
                                window.focus(&w.focus, cx);
                                cx.notify();
                            }
                        }),
                    )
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
                            .truncate()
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

    fn active_pane<'a>(&self, cx: &'a App) -> &'a FilePane {
        self.files[&self.active].pane.read(cx)
    }
    fn update_pane(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut FilePane, &mut Context<FilePane>),
    ) {
        self.files[&self.active].pane.update(cx, f);
    }
    fn shell(&self) -> Option<Entity<Shell>> {
        self.files[&self.active].shell.clone()
    }
    fn describe(&self, folder: &Location, cx: &App) -> String {
        if !folder.source.is_remote() {
            return folder.path.display().to_string();
        }
        let host = self
            .files
            .values()
            .find(|f| Arc::ptr_eq(&f.pane.read(cx).folder().source, &folder.source))
            .and_then(|f| f.shell.as_ref())
            .map(|s| s.read(cx).title.as_str())
            .unwrap_or("SFTP");
        format!(
            "{} · {}",
            host,
            folder.path.to_string_lossy().replace('\\', "/")
        )
    }
    fn close_active(&mut self, cx: &mut Context<Self>) {
        if self.files.len() == 1 && self.shell().is_some() {
            self.dismiss_preview();
            self.expanded = false;
            self.add_files(self.active, self.local.clone(), cx);
        } else {
            self.close(cx);
        }
        cx.notify();
    }
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dismiss_operations() {
            if self.expanded {
                self.expanded = false;
            } else if self.dismiss_preview().is_none() {
                if self.active_pane(cx).map_open() {
                    self.update_pane(cx, FilePane::toggle_map);
                } else {
                    self.notice = None;
                }
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }
    fn toolbar(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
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
            .flex()
            .items_center()
            .gap_1()
            .px_3()
            .h_11()
            .flex_shrink_0()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                button("columns", IconName::PanelLeft, "columns")
                    .label(label("split"))
                    .on_click(cx.listener(|w, _, _, cx| w.split(SplitAxis::Columns, cx))),
            )
            .child(
                button("rows", IconName::PanelBottom, "rows")
                    .on_click(cx.listener(|w, _, _, cx| w.split(SplitAxis::Rows, cx))),
            )
            .child(
                button("close", IconName::Close, "close")
                    .disabled(self.files.len() == 1 && self.shell().is_none())
                    .on_click(cx.listener(|w, _, _, cx| w.close_active(cx))),
            )
            .child(div().h_5().mx_1().w_px().bg(cx.theme().border))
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
                Button::new("ssh")
                    .small()
                    .ghost()
                    .label(if self.connecting {
                        label("connecting")
                    } else {
                        label("connect")
                    })
                    .tooltip("Ctrl+N")
                    .disabled(self.connecting)
                    .on_click(cx.listener(|w, _, window, cx| w.connect_dialog(window, cx))),
            )
            .child(
                Button::new("measure")
                    .small()
                    .ghost()
                    .label(label("measure"))
                    .tooltip(label("space"))
                    .disabled(
                        !self
                            .active_pane(cx)
                            .current()
                            .is_some_and(|e| e.kind == itinavis_files::Kind::Folder),
                    )
                    .on_click(cx.listener(|w, _, _, cx| w.update_pane(cx, FilePane::measure))),
            )
            .child(
                button("search", IconName::Search, "search")
                    .tooltip(format!("{}  Ctrl+F", label("search")))
                    .on_click(cx.listener(|w, _, win, cx| w.search_dialog(win, cx))),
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
            )
            .child(
                Button::new("preferences")
                    .small()
                    .ghost()
                    .icon(assets::IconName::Settings)
                    .accessibility_label(label("settings"))
                    .tooltip(label("settings"))
                    .on_click(cx.listener(|w, _, window, cx| w.preferences(window, cx))),
            )
            .child(self.operations_button(cx))
    }

    fn file_area(&self, cx: &Context<Self>) -> AnyElement {
        div()
            .size_full()
            .min_h_0()
            .min_w_0()
            .track_focus(&self.focus)
            .key_context(WORKSPACE_CONTEXT)
            .on_action(
                cx.listener(|w, _: &PreviousEntry, _, cx| {
                    w.update_pane(cx, |p, cx| p.step(-1, cx))
                }),
            )
            .on_action(
                cx.listener(|w, _: &NextEntry, _, cx| w.update_pane(cx, |p, cx| p.step(1, cx))),
            )
            .on_action(cx.listener(|w, _: &FirstItem, _, cx| {
                w.update_pane(cx, |p, cx| p.step(isize::MIN, cx))
            }))
            .on_action(cx.listener(|w, _: &LastItem, _, cx| {
                w.update_pane(cx, |p, cx| p.step(isize::MAX, cx))
            }))
            .on_action(cx.listener(|w, _: &OpenEntry, _, cx| w.update_pane(cx, FilePane::open)))
            .on_action(
                cx.listener(|w, _: &ParentFolder, _, cx| w.update_pane(cx, FilePane::parent)),
            )
            .on_action(
                cx.listener(|w, _: &RefreshFolder, _, cx| w.update_pane(cx, FilePane::reload)),
            )
            .on_action(cx.listener(|w, _: &Mark, _, cx| {
                w.update_pane(cx, |p, cx| {
                    p.mark(cx);
                    p.step(1, cx);
                })
            }))
            .on_action(cx.listener(|w, _: &MarkAll, _, cx| w.update_pane(cx, FilePane::mark_all)))
            .on_action(cx.listener(|w, _: &Measure, _, cx| w.update_pane(cx, FilePane::measure)))
            .on_action(cx.listener(|w, _: &SizeMap, _, cx| w.update_pane(cx, FilePane::toggle_map)))
            .on_action(
                cx.listener(|w, _: &GoBack, _, cx| w.update_pane(cx, |p, cx| p.history(false, cx))),
            )
            .on_action(
                cx.listener(|w, _: &GoForward, _, cx| {
                    w.update_pane(cx, |p, cx| p.history(true, cx))
                }),
            )
            .on_action(
                cx.listener(|w, _: &SortSize, _, cx| w.update_pane(cx, |p, cx| p.sort(true, cx))),
            )
            .on_action(
                cx.listener(|w, _: &SortName, _, cx| w.update_pane(cx, |p, cx| p.sort(false, cx))),
            )
            .on_action(cx.listener(|w, _: &NextPane, _, cx| w.next_pane(cx)))
            .on_action(cx.listener(|w, _: &TogglePreview, _, cx| w.toggle_preview(cx)))
            .on_action(cx.listener(|w, _: &SplitFiles, _, cx| w.split(SplitAxis::Columns, cx)))
            .on_action(cx.listener(|w, _: &CloseFiles, _, cx| w.close_active(cx)))
            .on_action(cx.listener(|w, _: &ViewFile, _, cx| w.view_file(cx)))
            .on_action(cx.listener(|w, _: &EditFile, _, cx| w.edit_file(cx)))
            .on_action(cx.listener(|w, _: &CopyFile, _, cx| w.copy_file(cx)))
            .on_action(cx.listener(|w, _: &MoveFile, win, cx| w.confirm_file(false, win, cx)))
            .on_action(cx.listener(|w, _: &DeleteFile, win, cx| w.confirm_file(true, win, cx)))
            .on_action(cx.listener(|w, _: &NewFolder, win, cx| w.path_dialog(true, win, cx)))
            .on_action(cx.listener(|w, _: &OpenPath, win, cx| w.path_dialog(false, win, cx)))
            .on_action(cx.listener(|w, _: &FindEntry, win, cx| w.search_dialog(win, cx)))
            .on_action(cx.listener(|w, _: &FindNext, _, cx| w.update_pane(cx, FilePane::find_next)))
            .on_action(cx.listener(|w, _: &FocusCommand, win, cx| w.focus_command(win, cx)))
            .on_action(cx.listener(|w, _: &Connect, win, cx| w.connect_dialog(win, cx)))
            .on_action(cx.listener(|w, _: &Operations, _, cx| w.toggle_transfers(cx)))
            .on_action(cx.listener(|w, _: &Preferences, win, cx| w.preferences(win, cx)))
            .on_action(cx.listener(|w, _: &Dismiss, win, cx| w.dismiss(win, cx)))
            .child(self.layout_view(&self.layout, cx))
            .into_any_element()
    }

    fn footer(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let pane = self.active_pane(cx);
        let view = pane.selected_file_path().is_some();
        let transfer = self.destination(cx).is_some();
        let key = |id: &'static str, k: &str| {
            Button::new(id)
                .small()
                .ghost()
                .label(format!("{k}  {}", label(id)))
        };
        div()
            .id("function-keys")
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .px_2()
            .py_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                key("refresh", "F2")
                    .on_click(cx.listener(|w, _, _, cx| w.update_pane(cx, FilePane::reload))),
            )
            .child(
                key("preview", "F3")
                    .disabled(!view)
                    .on_click(cx.listener(|w, _, _, cx| w.view_file(cx))),
            )
            .child(
                key("edit", "F4")
                    .disabled(!view || pane.folder().source.is_remote())
                    .on_click(cx.listener(|w, _, _, cx| w.edit_file(cx))),
            )
            .child(
                key("copy", "F5")
                    .disabled(!transfer)
                    .on_click(cx.listener(|w, _, _, cx| w.copy_file(cx))),
            )
            .child(
                key("move", "F6")
                    .disabled(!transfer || !pane.can_move())
                    .on_click(cx.listener(|w, _, win, cx| w.confirm_file(false, win, cx))),
            )
            .child(
                key("mkdir", "F7")
                    .disabled(!pane.ready())
                    .on_click(cx.listener(|w, _, win, cx| w.path_dialog(true, win, cx))),
            )
            .child(
                key("delete", "F8")
                    .disabled(!pane.can_delete())
                    .on_click(cx.listener(|w, _, win, cx| w.confirm_file(true, win, cx))),
            )
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = self.shell();
        let body = if let Some(shell) = shell.as_ref() {
            let term = self.terminal_area(shell, cx);
            if self.expanded {
                term
            } else {
                v_resizable(("terminal-split", self.active))
                    .child(resizable_panel().child(self.file_area(cx)))
                    .child(resizable_panel().child(term))
                    .into_any_element()
            }
        } else {
            self.file_area(cx)
        };
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .when(!self.expanded, |d| d.child(self.toolbar(cx)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|w, _, _, cx| {
                            if w.dismiss_operations() {
                                cx.notify();
                            }
                        }),
                    )
                    .child(body),
            )
            .when_some(self.settings_error.as_ref(), |d, e| {
                d.child(format!("{} · {e}", label("settings_error")))
            })
            .when_some(self.notice.clone(), |d, msg| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .text_sm()
                        .child(
                            div()
                                .id("status")
                                .flex_1()
                                .min_w_0()
                                .max_h_24()
                                .overflow_scroll()
                                .child(msg),
                        )
                        .child(
                            Button::new("dismiss")
                                .small()
                                .ghost()
                                .icon(IconName::Close)
                                .accessibility_label(label("dismiss"))
                                .on_click(cx.listener(|w, _, _, cx| {
                                    w.notice = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(shell.is_none() && self.settings.command, |d| {
                d.child(self.command_bar(cx))
            })
            .when(!self.expanded && self.settings.buttons, |d| {
                d.child(self.footer(cx))
            })
            .children(self.operations_panel(cx))
    }
}

fn bind_keys(cx: &mut App) {
    let context = Some(WORKSPACE_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", PreviousEntry, context),
        KeyBinding::new("down", NextEntry, context),
        KeyBinding::new("home", FirstItem, context),
        KeyBinding::new("end", LastItem, context),
        KeyBinding::new("enter", OpenEntry, context),
        KeyBinding::new("backspace", ParentFolder, context),
        KeyBinding::new("ctrl-r", RefreshFolder, context),
        KeyBinding::new("f2", RefreshFolder, context),
        KeyBinding::new("f3", ViewFile, context),
        KeyBinding::new("f4", EditFile, context),
        KeyBinding::new("f5", CopyFile, context),
        KeyBinding::new("f6", MoveFile, context),
        KeyBinding::new("f7", NewFolder, context),
        KeyBinding::new("f8", DeleteFile, context),
        KeyBinding::new("delete", DeleteFile, context),
        KeyBinding::new("ctrl-q", TogglePreview, context),
        KeyBinding::new("escape", Dismiss, context),
        KeyBinding::new("ctrl-t", SplitFiles, context),
        KeyBinding::new("ctrl-w", CloseFiles, context),
        KeyBinding::new("tab", NextPane, context),
        KeyBinding::new("insert", Mark, context),
        KeyBinding::new("ctrl-a", MarkAll, context),
        KeyBinding::new("space", Measure, context),
        KeyBinding::new("ctrl-shift-s", SizeMap, context),
        KeyBinding::new("alt-left", GoBack, context),
        KeyBinding::new("alt-right", GoForward, context),
        KeyBinding::new("ctrl-f6", SortSize, context),
        KeyBinding::new("ctrl-f3", SortName, context),
        KeyBinding::new("ctrl-l", OpenPath, context),
        KeyBinding::new("ctrl-f", FindEntry, context),
        KeyBinding::new("ctrl-g", FindNext, context),
        KeyBinding::new("ctrl-n", Connect, context),
        KeyBinding::new("ctrl-j", Operations, context),
        KeyBinding::new("ctrl-,", Preferences, context),
        KeyBinding::new("ctrl-down", FocusCommand, context),
    ]);
}
fn main() {
    itinavis_viewer::run_plugin_host();
    let path = std::env::args_os()
        .nth(1)
        .and_then(|path| std::path::absolute(path).ok())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| ".".into());
    application().with_assets(assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let options = WindowOptions {
            window_min_size: Some(size(px(760.), px(480.))),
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
        gpui_kit::open_window(options, cx, move |window, cx| {
            let folder = Location {
                source: Arc::new(LocalFiles),
                path,
            };
            cx.activate(true);
            cx.new(|cx| Workspace::new(folder, window, cx))
        })
        .detach_and_log_err(cx);
    });
}
