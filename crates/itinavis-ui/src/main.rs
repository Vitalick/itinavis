#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod bookmarks;
mod commands;
mod preferences;
mod remote;
mod settings;
mod terminal;
#[cfg(test)]
mod tests;
mod transfer;
mod view;
use commands::PathAction;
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
use itinavis_viewer::{Viewer, ViewerPlugin};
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
        ScanDetails,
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
        ChangeView,
        StartupView,
        TerminalColors,
        NavigateLeft,
        NavigateRight,
        Bookmarks,
        FilterEntries,
        ClearFilter,
        RenameEntry,
        EditFile
    ]
);

const WORKSPACE_CONTEXT: &str = "Workspace";

struct FileSlot {
    pane: Entity<FilePane>,
    _events: Subscription,
    shell: Option<Entity<Shell>>,
    command: Option<commands::CommandLine>,
    bookmarks: bookmarks::Scope,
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
    mode: view::WorkMode,
    solo: bool,
    settings_error: Option<String>,
    transfers: transfer::Transfers,
    notice: Option<String>,
    connecting: bool,
    expanded: bool,
    local: Location,
}

impl Workspace {
    fn new(folder: Location, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = Settings::read();
        let settings_error = settings.read_error.clone();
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
            mode: settings.startup.mode,
            solo: settings.startup.mode != view::WorkMode::Files && !settings.startup.dual,
            settings,
            settings_error,
            transfers: Default::default(),
            notice: None,
            connecting: false,
            expanded: false,
            local: folder.clone(),
        };
        workspace.add_files(0, folder.clone(), window, cx);
        // In SSH views the incoming SFTP pane supplies the other side.
        if workspace.settings.startup.dual && workspace.mode == view::WorkMode::Files {
            let second = workspace.split_leaf(0, SplitAxis::Columns);
            workspace.add_files(second, folder, window, cx);
        }
        workspace
    }

    fn add_files(
        &mut self,
        id: PaneId,
        folder: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let remote = folder.source.is_remote();
        let pane = cx.new(|cx| FilePane::new(folder, self.settings.options, cx));
        let mode = self
            .files
            .get(&self.active)
            .map_or(self.settings.startup.navigation, |slot| {
                slot.pane.read(cx).navigation()
            });
        pane.update(cx, |p, cx| {
            p.set_active(self.active == id, cx);
            p.set_navigation(mode, cx);
        });
        let events =
            cx.subscribe_in(
                &pane,
                window,
                move |workspace, pane, event, win, cx| match event {
                    PaneEvent::Activate => {
                        workspace.activate(id, cx);
                        cx.notify();
                    }
                    PaneEvent::Rename => {
                        workspace.activate(id, cx);
                        workspace.path_dialog(PathAction::Rename, win, cx);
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
                        workspace.activate(id, cx);
                        if workspace
                            .preview
                            .as_ref()
                            .is_none_or(|link| link.source != id)
                        {
                            workspace.toggle_preview(cx);
                        }
                    }
                },
            );
        self.files.insert(
            id,
            FileSlot {
                pane,
                _events: events,
                shell: None,
                command: (!remote).then(|| commands::CommandLine::new(id, window, cx)),
                bookmarks: bookmarks::Scope::new(remote, cx),
            },
        );
    }

    fn activate(&mut self, id: PaneId, cx: &mut Context<Self>) {
        if self.active != id {
            if let Some(old) = self.files.get(&self.active) {
                old.pane.update(cx, |p, cx| p.set_active(false, cx));
            }
            self.active = id;
            self.update_pane(cx, |p, cx| p.set_active(true, cx));
            cx.notify();
        }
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
        if self.preview.is_none() && self.active_pane(cx).on_parent() {
            return;
        }
        self.show_preview(None, cx);
    }

    fn show_preview(&mut self, plugin: Option<ViewerPlugin>, cx: &mut Context<Self>) {
        if self.dismiss_preview() == Some(self.active) && plugin.is_none() {
            cx.notify();
            return;
        }
        let source = self.active;
        let neighbor = self.layout.neighbor(source);
        let target = neighbor.unwrap_or_else(|| self.split_leaf(source, SplitAxis::Columns));
        let selected = self.files[&source].pane.read(cx).selected_file();
        let pane = cx.new(|cx| {
            let mut pane = PreviewPane::new(self.viewer.clone());
            pane.show_with(selected, plugin, cx);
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

    fn split(&mut self, axis: SplitAxis, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_preview();
        self.solo = false;
        let folder = self.files[&self.active].pane.read(cx).folder().clone();
        let id = self.split_leaf(self.active, axis);
        self.add_files(id, folder, window, cx);
        let shell = self.files[&self.active].shell.clone();
        let bookmarks = self.files[&self.active].bookmarks.clone();
        if let Some(slot) = self.files.get_mut(&id) {
            slot.shell = shell;
            slot.bookmarks = bookmarks;
        }
        self.activate(id, cx);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.dismiss_preview();
        self.expanded = false;
        if let Some(next) = self.layout.neighbor(self.active) {
            self.layout.close(self.active);
            self.files.remove(&self.active);
            self.activate(next, cx);
        }
        cx.notify();
    }

    fn next_pane(&mut self, cx: &mut Context<Self>) {
        self.expanded = false;
        if self.solo {
            self.dismiss_preview();
        }
        let visible = |id: &&PaneId| self.preview.as_ref().is_none_or(|v| v.target != **id);
        if let Some(next) = self
            .files
            .keys()
            .filter(visible)
            .find(|id| **id > self.active)
            .or_else(|| self.files.keys().find(visible))
        {
            self.activate(*next, cx);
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
                                w.activate(id, cx);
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
                            .flex()
                            .items_center()
                            .h_8()
                            .px_3()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .bg(cx.theme().sidebar)
                            .border_b_2()
                            .border_color(if id == self.active {
                                cx.theme().link
                            } else {
                                cx.theme().border
                            })
                            .child(div().min_w_0().flex_1().truncate().child(title))
                            .when(preview.is_none(), |d| {
                                d.child(
                                    Button::new("rename-entry")
                                        .small()
                                        .ghost()
                                        .label(label("rename_entry"))
                                        .tooltip("F2 · Shift+F6")
                                        .disabled(
                                            !self.files[&id].pane.read(cx).has_single_selection(),
                                        )
                                        .on_click(cx.listener(move |w, _, win, cx| {
                                            w.activate(id, cx);
                                            w.path_dialog(PathAction::Rename, win, cx);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("bookmarks")
                                        .small()
                                        .ghost()
                                        .icon(assets::IconName::Star)
                                        .accessibility_label(label("bookmarks"))
                                        .tooltip(format!("{}  Ctrl+D", label("bookmarks")))
                                        .on_click(cx.listener(move |w, _, win, cx| {
                                            w.activate(id, cx);
                                            w.bookmark_dialog(win, cx);
                                            cx.notify();
                                        })),
                                )
                            }),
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
    fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.files.len() == 1 && self.shell().is_some() {
            self.dismiss_preview();
            self.expanded = false;
            self.add_files(self.active, self.local.clone(), window, cx);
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
            .child(self.files_menu(cx))
            .child(
                button("columns", IconName::PanelLeft, "columns")
                    .label(label("split"))
                    .on_click(cx.listener(|w, _, win, cx| w.split(SplitAxis::Columns, win, cx))),
            )
            .child(
                button("rows", IconName::PanelBottom, "rows")
                    .on_click(cx.listener(|w, _, win, cx| w.split(SplitAxis::Rows, win, cx))),
            )
            .child(
                button("close", IconName::Close, "close")
                    .disabled(self.files.len() == 1 && self.shell().is_none())
                    .on_click(cx.listener(|w, _, win, cx| w.close_active(win, cx))),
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
            .child(self.view_menu(cx))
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
            .on_action(cx.listener(|w, _: &ScanDetails, win, cx| {
                w.update_pane(cx, |p, cx| p.scan_details(win, cx))
            }))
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
            .on_action(
                cx.listener(|w, _: &SplitFiles, win, cx| w.split(SplitAxis::Columns, win, cx)),
            )
            .on_action(cx.listener(|w, _: &CloseFiles, win, cx| w.close_active(win, cx)))
            .on_action(cx.listener(|w, _: &ViewFile, _, cx| w.view_file(cx)))
            .on_action(cx.listener(|w, _: &EditFile, _, cx| w.edit_file(cx)))
            .on_action(cx.listener(|w, _: &CopyFile, win, cx| w.copy_file(win, cx)))
            .on_action(cx.listener(|w, _: &MoveFile, win, cx| w.confirm_file(false, win, cx)))
            .on_action(cx.listener(|w, _: &DeleteFile, win, cx| w.confirm_file(true, win, cx)))
            .on_action(
                cx.listener(|w, _: &NewFolder, win, cx| w.path_dialog(PathAction::Create, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &RenameEntry, win, cx| {
                    w.path_dialog(PathAction::Rename, win, cx)
                }),
            )
            .on_action(
                cx.listener(|w, _: &OpenPath, win, cx| w.path_dialog(PathAction::Open, win, cx)),
            )
            .on_action(cx.listener(|w, _: &FilterEntries, win, cx| {
                w.update_pane(cx, |p, cx| p.filter_dialog(win, cx))
            }))
            .on_action(
                cx.listener(|w, _: &ClearFilter, _, cx| w.update_pane(cx, FilePane::clear_filter)),
            )
            .on_action(cx.listener(|w, _: &Bookmarks, win, cx| w.bookmark_dialog(win, cx)))
            .on_action(cx.listener(|w, _: &ChangeView, win, cx| {
                w.environment_dialog(view::Purpose::Current, win, cx)
            }))
            .on_action(cx.listener(|w, _: &StartupView, win, cx| {
                w.environment_dialog(view::Purpose::Startup, win, cx)
            }))
            .on_action(cx.listener(|w, _: &TerminalColors, win, cx| w.colors_dialog(win, cx)))
            .on_action(cx.listener(|w, _: &NavigateLeft, _, cx| {
                w.update_pane(cx, |p, cx| p.navigate_side(false, cx))
            }))
            .on_action(cx.listener(|w, _: &NavigateRight, _, cx| {
                w.update_pane(cx, |p, cx| p.navigate_side(true, cx))
            }))
            .on_action(cx.listener(|w, _: &FindEntry, win, cx| w.search_dialog(win, cx)))
            .on_action(cx.listener(|w, _: &FindNext, _, cx| w.update_pane(cx, FilePane::find_next)))
            .on_action(cx.listener(|w, _: &FocusCommand, win, cx| w.focus_command(win, cx)))
            .on_action(cx.listener(|w, _: &Connect, win, cx| w.connect_dialog(win, cx)))
            .on_action(cx.listener(|w, _: &Operations, _, cx| w.toggle_transfers(cx)))
            .on_action(cx.listener(|w, _: &Preferences, win, cx| w.preferences(win, cx)))
            .on_action(cx.listener(|w, _: &Dismiss, win, cx| w.dismiss(win, cx)))
            .child(if self.solo {
                let mut visible = Layout::Pane(self.active);
                if let Some(preview) = &self.preview {
                    visible.split(self.active, preview.target, SplitAxis::Columns);
                }
                self.layout_view(&visible, cx)
            } else {
                self.layout_view(&self.layout, cx)
            })
            .into_any_element()
    }

    fn footer(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let pane = self.active_pane(cx);
        let view = pane.selected_file_path().is_some();
        let transfer = self.destination(cx).is_some();
        let narrow = window.viewport_size().width < window.rem_size() * 55.;
        let key = |id: &'static str, k: &str| {
            Button::new(id)
                .small()
                .when(narrow, |b| b.xsmall())
                .ghost()
                .label(format!("{k} {}", label(id)))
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
                key("rename_entry", "F2")
                    .tooltip("F2 · Shift+F6")
                    .disabled(!pane.has_single_selection())
                    .on_click(
                        cx.listener(|w, _, win, cx| w.path_dialog(PathAction::Rename, win, cx)),
                    ),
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
                    .on_click(cx.listener(|w, _, win, cx| w.copy_file(win, cx))),
            )
            .child(
                key("move", "F6")
                    .disabled(!transfer || !pane.can_move())
                    .on_click(cx.listener(|w, _, win, cx| w.confirm_file(false, win, cx))),
            )
            .child(
                key("mkdir", "F7").disabled(!pane.can_create()).on_click(
                    cx.listener(|w, _, win, cx| w.path_dialog(PathAction::Create, win, cx)),
                ),
            )
            .child(
                key("delete", "F8")
                    .disabled(!pane.has_single_selection())
                    .on_click(cx.listener(|w, _, win, cx| w.confirm_file(true, win, cx))),
            )
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = self.shell().filter(|_| self.mode != view::WorkMode::Files);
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
            .when_some(
                self.files[&self.active]
                    .command
                    .as_ref()
                    .filter(|_| self.settings.command),
                |d, command| d.child(self.command_bar(command, cx)),
            )
            .when(!self.expanded && self.settings.buttons, |d| {
                d.child(self.footer(window, cx))
            })
            .children(self.operations_panel(cx))
    }
}

fn bind_keys(cx: &mut App) {
    let context = Some(WORKSPACE_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", PreviousEntry, context),
        KeyBinding::new("left", NavigateLeft, context),
        KeyBinding::new("right", NavigateRight, context),
        KeyBinding::new("ctrl-shift-l", ChangeView, context),
        KeyBinding::new("ctrl-alt-l", StartupView, context),
        KeyBinding::new("ctrl-shift-p", TerminalColors, context),
        KeyBinding::new("down", NextEntry, context),
        KeyBinding::new("home", FirstItem, context),
        KeyBinding::new("end", LastItem, context),
        KeyBinding::new("enter", OpenEntry, context),
        KeyBinding::new("backspace", ParentFolder, context),
        KeyBinding::new("ctrl-r", RefreshFolder, context),
        KeyBinding::new("f2", RenameEntry, context),
        KeyBinding::new("f3", ViewFile, context),
        KeyBinding::new("f4", EditFile, context),
        KeyBinding::new("f5", CopyFile, context),
        KeyBinding::new("f6", MoveFile, context),
        KeyBinding::new("shift-f6", RenameEntry, context),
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
        KeyBinding::new("ctrl-shift-e", ScanDetails, context),
        KeyBinding::new("alt-left", GoBack, context),
        KeyBinding::new("alt-right", GoForward, context),
        KeyBinding::new("ctrl-f6", SortSize, context),
        KeyBinding::new("ctrl-f3", SortName, context),
        KeyBinding::new("ctrl-l", OpenPath, context),
        KeyBinding::new("ctrl-d", Bookmarks, context),
        KeyBinding::new("ctrl-f12", FilterEntries, context),
        KeyBinding::new("ctrl-f10", ClearFilter, context),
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
    application().with_assets(assets::AllAssets).run(move |cx| {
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
            let workspace = cx.new(|cx| Workspace::new(folder, window, cx));
            let owner = workspace.downgrade();
            window.on_next_frame(move |win, cx| {
                let _ = owner.update(cx, |w, cx| w.startup(win, cx));
            });
            workspace
        })
        .detach_and_log_err(cx);
    });
}
