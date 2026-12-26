#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod addons;
mod administrator;
mod bookmarks;
mod commands;
mod controls;
mod editor;
mod icons;
mod launch;
mod linked;
mod menus;
mod migration;
mod plugin_settings;
mod preferences;
mod properties;
mod remote;
mod search_bar;
mod selection_tree;
mod settings;
mod sidebar_tree;
mod sql;
mod startup;
mod tabs;
mod terminal;
#[cfg(test)]
mod tests;
mod text_font;
mod transfer;
mod updates;
mod versions;
mod view;
#[cfg(all(test, target_os = "windows"))]
mod visual_check;
#[cfg(all(test, target_os = "linux"))]
mod visual_check {
    mod fonts;
}
use gpui_kit::component::{
    WindowExt,
    input::{InputEvent, InputState},
};
use itinavis_ui_components::{Button, Input};
use std::path::PathBuf;
use terminal::Shell;

use gpui_kit::{
    component::{ActiveTheme, Disableable, IconName, Selectable, Sizable, button::ButtonVariants},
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
        MarkRange,
        ExtendUp,
        ExtendDown,
        ExtendLeft,
        ExtendRight,
        ExtendHome,
        ExtendEnd,
        PageBack,
        PageForward,
        ExtendPageBack,
        ExtendPageForward,
        EntryMenu,
        FindFiles,
        NextEntry,
        MainMenu,
        ToggleMenuWithAlt,
        ShortcutHelp,
        OpenEntry,
        OpenExternalEntry,
        ParentFolder,
        RefreshFolder,
        CopyFile,
        CopyFilesToClipboard,
        PasteFiles,
        NextPane,
        TogglePreview,
        ToggleHidden,
        QuitItinavis,
        MinimizeWindow,
        BranchView,
        BriefList,
        DetailedList,
        Dismiss,
        NewTab,
        CloseTab,
        NextTab,
        PreviousTab,
        ReopenTab,
        LeftDrive,
        RightDrive,
        ActiveDrive,
        SwapPanes,
        SplitFiles,
        CloseFiles,
        ViewFile,
        EntryProperties,
        NewFolder,
        DeleteFile,
        DeleteFilePermanently,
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
        LocalTerminal,
        TerminalDispatch,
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
        RenameBatch,
        EditFile
    ]
);

const WORKSPACE_CONTEXT: &str = "Workspace";
const SEARCH_CONTEXT: &str = "SearchTab";

struct FileSlot {
    attempt: Option<Entity<remote::Attempt>>,
    resume: Option<tabs::Resume>,
    resume_view: Option<Box<tabs::ResumeView>>,
    // Transient startup and credential work before a shell or connection attempt exists.
    resume_state: std::cell::Cell<Option<tabs::TabState>>,
    pane: Entity<FilePane>,
    _events: Subscription,
    temporary_options: menus::TabOptions,
    shell: Option<Entity<Shell>>,
    session: Option<Arc<remote::Live>>,
    terminal_tab: bool,
    command: Option<commands::CommandLine>,
    bookmarks: bookmarks::Scope,
    title: Option<String>,
    connection_number: usize,
    pinned: bool,
}

struct QuickView {
    source: PaneId,
    target: PaneId,
    temporary: bool,
    pane: Entity<PreviewPane>,
    editing: bool,
}

struct Workspace {
    handle: AnyWindowHandle,
    after_restart: Option<administrator::Target>,
    drag_origin: Option<std::rc::Rc<itinavis_files_ui::DraggedFiles>>,
    file_drop_target: Option<transfer::FileDropTarget>,
    layout: Layout,
    files: BTreeMap<tabs::TabId, FileSlot>,
    groups: BTreeMap<PaneId, tabs::Group>,
    ratios: BTreeMap<PaneId, f32>,
    closed: std::collections::VecDeque<tabs::ClosedTab>,
    recent: Vec<tabs::TabId>,
    ctrl_tab_cycle: Option<tabs::TabCycle>,
    secondary_window: bool,
    window_areas: tabs::WindowAreas,
    restored: bool,
    placement: Option<tabs::WindowPlacement>,
    pending_save: Option<Task<()>>,
    pending_placement: Option<Task<()>>,
    layout_writer: tabs::LayoutWriter,
    closed_windows: Vec<tabs::SavedLayout>,
    layout_epoch: usize,
    divider: Option<tabs::DividerDrag>,
    hovered_divider: Option<PaneId>,
    active: PaneId,
    next_id: PaneId,
    preview: Option<QuickView>,
    viewer: Arc<Viewer>,
    focus: FocusHandle,
    settings: Settings,
    layout_startup: view::Environment,
    menus: menus::MenuState,
    activities: itinavis_files_ui::Activities,
    command_dispatch: Option<Entity<terminal::Dispatch>>,
    command_library: Option<Entity<terminal::Library>>,
    command_left: std::rc::Rc<std::cell::Cell<Pixels>>,
    tab_popup: Option<tabs::TabPopup>,
    mode: view::WorkMode,
    solo: bool,
    settings_error: Option<String>,
    transfers: transfer::Transfers,
    editor: Option<Entity<editor::Documents>>,
    linked: Option<linked::Pair>,
    notice: Option<String>,
    connecting: bool,
    sudo_opening: std::collections::HashSet<EntityId>,
    servers: Option<Entity<remote::Manager>>,
    server_store: remote::ServerStore,
    server_view: remote::ServerView,
    plugin_sections: Vec<remote::PluginSection>,
    server_focus: FocusHandle,
    server_dialog_return: Option<Subscription>,
    server_queue: std::collections::VecDeque<remote::Request>,
    expanded: bool,
    local: Location,
    start_page: Option<startup::StartPage>,
}

impl Workspace {
    fn new(folder: Location, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::open_workspace(folder, false, window, cx)
    }

    fn open_workspace(
        folder: Location,
        secondary_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::init_workspace(folder, secondary_window, false, window, cx)
    }

    fn init_workspace(
        folder: Location,
        secondary_window: bool,
        empty: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = Settings::read();
        Self::configure_file_drag(cx);
        let file_drop_target = Self::install_file_target(window, cx).unwrap_or_else(|error| {
            eprintln!("Failed to register file drop target: {error}");
            None
        });
        let settings_error = settings.read_error.clone();
        gpui_kit::component::set_locale(settings.language);
        settings.viewers.size_units.apply();
        settings.appearance.apply(window, cx);
        cx.observe_window_appearance(window, |workspace, window, cx| {
            workspace.settings.appearance.apply(window, cx);
        })
        .detach();
        cx.observe_window_activation(window, |workspace, win, cx| {
            workspace.menus.cancel_alt();
            if !win.is_window_active() {
                workspace.ctrl_tab_cycle = None;
                if workspace.divider.take().is_some() {
                    cx.notify();
                }
                Self::cancel_tab_capture(win, cx);
            } else {
                workspace.transfers.attention.clear(win);
                if cx.platform_info().is_mac() {
                    cx.notify();
                }
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut workspace = Self {
            handle: window.window_handle(),
            after_restart: None,
            drag_origin: None,
            file_drop_target,
            layout: Layout::Pane(0),
            files: BTreeMap::new(),
            groups: BTreeMap::from([(0, tabs::Group::new(0))]),
            ratios: BTreeMap::new(),
            closed: Default::default(),
            recent: vec![0],
            ctrl_tab_cycle: None,
            secondary_window,
            window_areas: Default::default(),
            restored: false,
            placement: tabs::WindowPlacement::capture(window, cx),
            pending_save: None,
            pending_placement: None,
            layout_writer: Default::default(),
            closed_windows: Vec::new(),
            layout_epoch: 0,
            divider: None,
            hovered_divider: None,
            active: 0,
            next_id: 1,
            preview: None,
            viewer: Arc::new(Viewer::default()),
            focus,
            mode: settings.startup.mode,
            layout_startup: settings.startup,
            menus: Default::default(),
            activities: itinavis_files_ui::Activities::tabbed(),
            command_dispatch: None,
            command_library: None,
            command_left: Default::default(),
            tab_popup: None,
            solo: settings.startup.mode != view::WorkMode::Files && !settings.startup.dual,
            settings,
            settings_error,
            transfers: Default::default(),
            editor: None,
            linked: None,
            notice: None,
            connecting: false,
            sudo_opening: Default::default(),
            servers: None,
            server_store: Default::default(),
            server_view: Default::default(),
            plugin_sections: remote::PluginSection::registered(cx),
            server_focus: Self::server_panel_focus(window, cx),
            server_dialog_return: None,
            server_queue: Default::default(),
            expanded: false,
            local: folder.clone(),
            start_page: None,
        };
        Self::register_window(window, cx);
        // All windows share one profile. The first changed copy saves and
        // propagates it, subsequent observers see the already applied mode.
        cx.observe_global::<itinavis_viewer_ui::ViewChanged>(|w, cx| {
            let change = cx.global::<itinavis_viewer_ui::ViewChanged>();
            if w.settings.viewers.record_mode(&change.0, change.1) {
                w.configure_viewers(cx);
                for slot in w.files.values() {
                    slot.pane.update(cx, |pane, _| w.setup_file_content(pane));
                }
                w.save_settings(cx);
            }
        })
        .detach();
        cx.observe_window_bounds(window, |w, win, cx| {
            if let Some(placement) = tabs::WindowPlacement::capture(win, cx)
                && w.placement.as_ref() != Some(&placement)
            {
                w.placement = Some(placement);
                w.schedule_placement_save(cx);
                w.schedule_layout_save(cx);
            }
        })
        .detach();
        cx.observe_self(|w, cx| w.schedule_layout_save(cx)).detach();
        if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Files) && !secondary_window {
            workspace.groups.clear();
            workspace.recent.clear();
            return workspace;
        }
        if secondary_window {
            workspace.mode = view::WorkMode::Files;
            workspace.solo = false;
            if empty {
                workspace.groups.clear();
                workspace.recent.clear();
            } else {
                workspace.add_files(0, folder, window, cx);
            }
            return workspace;
        }
        if itinavis_plugins::enabled(itinavis_plugins::Plugin::Transfers) {
            workspace.load_recovery(cx);
        }
        workspace.open_startup_folders(startup::explicit_folder(), window, cx);
        workspace
    }

    fn setup_file_content(&self, pane: &mut FilePane) {
        pane.set_icon_rules(&self.settings.icon_rules);
        if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Viewer) {
            return;
        }
        let viewer = self.viewer.clone();
        let rules = self.settings.viewers.clone();
        pane.set_gallery_factory(move || {
            let mut view = PreviewPane::new(viewer.clone());
            view.configure(rules.clone());
            view
        });
    }

    fn add_files(
        &mut self,
        id: PaneId,
        folder: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = self.settings.pane_options(self.group(id));
        // A restored server tab replaces its disconnected placeholder in
        // place. Keep the tab's explicit design across that replacement.
        let design = self
            .files
            .get(&id)
            .and_then(|slot| slot.pane.read(cx).design_override());
        let pane = cx.new(|cx| FilePane::new(folder, options, cx));
        let mode = self
            .files
            .get(&self.active)
            .map_or(self.settings.startup.navigation, |slot| {
                slot.pane.read(cx).navigation()
            });
        pane.update(cx, |p, cx| {
            self.setup_file_content(p);
            p.set_activities(self.activities.clone());
            p.set_active(self.active == id, cx);
            p.set_design(design, cx);
            p.set_columns(self.settings.columns_for(self.group(id)), cx);
            p.set_navigation(options.navigation.unwrap_or(mode), cx);
        });
        self.attach_pane(id, pane, window, cx);
    }

    fn attach_pane(
        &mut self,
        id: PaneId,
        pane: Entity<FilePane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let remote = pane.read(cx).folder().host_entry().source.is_remote();
        let events = Self::subscribe_pane(id, &pane, window, cx);
        let command = (!remote && !pane.read(cx).is_activity())
            .then(|| commands::CommandLine::new(id, &pane, window, cx));
        self.files.insert(
            id,
            FileSlot {
                resume: None,
                resume_view: None,
                resume_state: Default::default(),
                attempt: None,
                pane,
                _events: events,
                temporary_options: Default::default(),
                title: None,
                connection_number: 1,
                pinned: false,
                shell: None,
                session: None,
                terminal_tab: false,
                command,
                bookmarks: bookmarks::Scope::new(remote, cx),
            },
        );
    }

    fn subscribe_pane(
        id: PaneId,
        pane: &Entity<FilePane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        if pane.read(cx).folder().host_entry().source.is_remote() {
            let owner = cx.weak_entity();
            pane.update(cx, |p, _| {
                p.set_header_tools(move |pane, cx| {
                    owner
                        .upgrade()?
                        .read(cx)
                        .session_tools(id, pane, &owner, cx)
                });
            });
        }
        cx.subscribe_in(
            pane,
            window,
            move |workspace, pane, event, win, cx| match event {
                PaneEvent::AccessDenied(path) => {
                    if workspace.active == id {
                        workspace.offer_admin(administrator::Target::Folder(path.clone()), win, cx);
                    }
                }
                PaneEvent::Renamed(folder, path) => {
                    workspace.refresh_panes(folder, path.as_deref().map(|p| (pane, p)), cx);
                    for other in Workspace::other_workspaces(cx) {
                        other.update(cx, |w, cx| w.refresh_panes(folder, None, cx));
                    }
                }
                PaneEvent::OpenActivity(host) => {
                    workspace.dismiss_preview();
                    let group = workspace.group(id);
                    let tabs = &mut workspace.groups.get_mut(&group).unwrap().tabs;
                    let index = tabs.iter().position(|&t| t == id).unwrap();
                    let next = workspace.next_id;
                    workspace.next_id += 1;
                    tabs.insert(index + 1, next);
                    workspace.attach_pane(next, host.clone(), win, cx);
                    workspace.select_tab(next, win, cx);
                }
                PaneEvent::CloseActivity => workspace.close_tab(id, win, cx),
                PaneEvent::ExpandActivity => workspace.select_tab(id, win, cx),
                PaneEvent::DropFiles(drop) => workspace.drop_on_folder(id, drop, win, cx),
                PaneEvent::DragLocalFiles(files) => workspace.drag_files_out(files, win, cx),
                PaneEvent::Reveal => {
                    if !win.is_window_active() {
                        win.activate_window();
                    }
                    workspace.select_tab(id, win, cx);
                }
                PaneEvent::Activate | PaneEvent::FocusList => {
                    workspace.activate(id, cx);
                    if matches!(event, PaneEvent::FocusList) {
                        win.focus(&workspace.focus, cx);
                    }
                    cx.notify();
                }
                PaneEvent::OpenPath => {
                    workspace.activate(id, cx);
                    pane.update(cx, |p, cx| p.edit_path(win, cx));
                }
                PaneEvent::OpenServer(address) => {
                    workspace.activate(id, cx);
                    workspace.open_server_address(address, win, cx);
                }
                PaneEvent::LocalTerminal(path) => {
                    workspace.activate(id, cx);
                    workspace.choose_local_terminal(id, Some(true), Some(path.clone()), win, cx);
                }
                PaneEvent::Bookmarks => {
                    workspace.activate(id, cx);
                    workspace.bookmark_menu(win, cx);
                }
                PaneEvent::CopyLocalFiles(paths) => {
                    workspace.activate(id, cx);
                    win.focus(&workspace.focus, cx);
                    workspace.copy_local_paths(paths, cx);
                }
                PaneEvent::CopyToClipboard | PaneEvent::PasteFiles => {
                    workspace.activate(id, cx);
                    win.focus(&workspace.focus, cx);
                    if matches!(event, PaneEvent::CopyToClipboard) {
                        workspace.copy_files_to_clipboard(win, cx);
                    } else {
                        workspace.paste_files(win, cx);
                    }
                }
                PaneEvent::Rename => {
                    workspace.activate(id, cx);
                    workspace.perform(menus::Item::Rename, win, cx);
                }
                PaneEvent::Command(command) => {
                    workspace.activate(id, cx);
                    workspace.perform(menus::Item::from(*command), win, cx);
                }
                PaneEvent::ColumnsChanged => {
                    let group = workspace.group(id);
                    let old = workspace.settings.columns_for(group);
                    let mut saved = pane.read(cx).columns().clone();
                    // Headers and named layouts belong to the pane. Sort order and
                    // listing mode live in the tab and are included in its snapshot.
                    for (dst, base) in [
                        (&mut saved.local, &old.local),
                        (&mut saved.remote, &old.remote),
                    ] {
                        dst.sort.clone_from(&base.sort);
                        dst.brief = base.brief;
                        dst.layout = base.layout;
                    }
                    if saved != old {
                        workspace.settings.pane_columns.insert(group, saved);
                        workspace.save_settings(cx);
                        for &tab in &workspace.groups[&group].tabs {
                            if tab != id {
                                workspace.refresh_tab_columns(tab, cx);
                            }
                        }
                    }
                    cx.notify();
                }
                PaneEvent::Selection => {
                    if workspace.active == id && workspace.resume_admin_open(win, cx) {
                        return;
                    }
                    cx.notify();
                    workspace.follow_folder(id, cx);
                    if let Some(link) = &workspace.preview
                        && link.source == id
                        && !link.editing
                    {
                        if pane.read(cx).is_computer() {
                            workspace.dismiss_preview();
                            return;
                        }
                        let selected = pane.read(cx).selected_file();
                        let size = pane.read(cx).current().and_then(|e| e.size);
                        link.pane
                            .update(cx, |p, cx| p.show_sized(selected, None, size, cx));
                    }
                }
                PaneEvent::Launch { file, external } => {
                    workspace.activate(id, cx);
                    workspace.launch_file(file.clone(), *external, win, cx);
                }
                PaneEvent::OpenTrash => workspace.open_trash(cx),
                PaneEvent::OpenLocalTab(root) => {
                    workspace.create_tab(id, Some(workspace.local.at(root.clone())), win, cx);
                }
                PaneEvent::Properties => {
                    workspace.activate(id, cx);
                    workspace.perform(menus::Item::Properties, win, cx);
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
        )
    }

    fn activate(&mut self, id: PaneId, cx: &mut Context<Self>) {
        let group = self.group(id);
        if self.groups[&group].active != id {
            self.dismiss_preview();
            self.groups.get_mut(&group).unwrap().active = id;
        }
        if self.active != id {
            self.recent
                .retain(|&t| t != id && self.files.contains_key(&t));
            self.recent.push(id);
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
        self.divider = None;
        self.layout.split(self.group(id), new_id, axis);
        self.groups.insert(new_id, tabs::Group::new(new_id));
        new_id
    }

    fn dismiss_preview(&mut self) -> Option<PaneId> {
        let link = self.preview.take()?;
        self.divider = None;
        if link.temporary {
            self.layout.close(link.target);
        }
        Some(link.source)
    }

    fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.show_preview(None, cx);
    }

    fn show_preview(&mut self, plugin: Option<ViewerPlugin>, cx: &mut Context<Self>) {
        if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Viewer) {
            self.notice = Some(label("plugins.unavailable"));
            cx.notify();
            return;
        }
        if self.dismiss_preview() == Some(self.active) && plugin.is_none() {
            cx.notify();
            return;
        }
        self.attach_preview(plugin, false, cx);
    }

    fn attach_preview(
        &mut self,
        plugin: Option<ViewerPlugin>,
        editing: bool,
        cx: &mut Context<Self>,
    ) {
        let source = self.active;
        let group = self.group(source);
        self.divider = None;
        // A preview belongs beside its source. Preserve any panes above or
        // below it and create a temporary column if the nearest split is rows.
        let neighbor = self
            .layout
            .neighbor_position(group)
            .and_then(|(id, axis, _)| (axis == SplitAxis::Columns).then_some(id));
        let target = neighbor.unwrap_or_else(|| {
            let id = self.next_id;
            self.next_id += 1;
            self.layout.split(group, id, SplitAxis::Columns);
            id
        });
        let selected = self.files[&source].pane.read(cx).selected_file();
        let pane = cx.new(|cx| {
            let mut pane = PreviewPane::new(self.viewer.clone());
            pane.configure(self.settings.viewers.clone());
            let size = self.files[&source]
                .pane
                .read(cx)
                .current()
                .and_then(|e| e.size);
            if !editing {
                pane.open_selected(selected, plugin, size, cx);
            }
            pane
        });
        cx.subscribe(
            &pane,
            |_, _, _: &itinavis_viewer_ui::EditabilityChanged, cx| cx.notify(),
        )
        .detach();
        cx.subscribe(
            &pane,
            |w, sender, denied: &itinavis_viewer_ui::AccessDenied, cx| {
                if w.preview
                    .as_ref()
                    .is_some_and(|p| p.pane == sender && p.source == w.active)
                {
                    w.preview_denied(denied.0.clone(), cx);
                }
            },
        )
        .detach();
        self.preview = Some(QuickView {
            source,
            target,
            temporary: neighbor.is_none(),
            pane,
            editing,
        });
        cx.notify();
    }

    fn split(&mut self, axis: SplitAxis, window: &mut Window, cx: &mut Context<Self>) {
        if self.files[&self.active].terminal_tab {
            self.open_channel(self.active, true, Some(axis), window, cx);
            return;
        }
        self.dismiss_preview();
        self.solo = false;
        let source = self.active_pane(cx);
        let folder = source.folder().clone();
        let view = tabs::FileTabView::capture(source);
        let id = self.split_leaf(self.active, axis);
        self.add_files(id, folder, window, cx);
        self.copy_session(self.active, id, cx);
        self.files[&id].pane.update(cx, |p, cx| view.apply(p, cx));
        self.activate(id, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_error = self.settings.save().err().map(|e| e.to_string());
        if self.settings_error.is_none() {
            self.share_settings(cx);
        }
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
        let slot = self.files.get(&self.active)?;
        if slot.attempt.is_some() {
            return None;
        }
        slot.shell.clone()
    }
    fn describe(&self, folder: &Location, cx: &App) -> String {
        if let Some(name) = itinavis_files_ui::archive::name(folder) {
            return format!("{name} · {}", folder.display_path());
        }
        if folder.source.virtual_directories() {
            return folder.source.display_path(&folder.path);
        }
        if !folder.source.is_remote() {
            return folder.path.display().to_string();
        }
        let host = self
            .files
            .values()
            .find(|f| Arc::ptr_eq(&f.pane.read(cx).folder().source, &folder.source))
            .and_then(|f| f.session.as_ref())
            .map(|s| s.title.as_str())
            .unwrap_or("SFTP");
        format!(
            "{}{} · {}",
            if folder.source.is_elevated() {
                "SUDO · "
            } else {
                ""
            },
            host,
            folder.path.to_string_lossy().replace('\\', "/")
        )
    }
    fn interrupt_listing(&self, cx: &mut Context<Self>) -> bool {
        let Some(slot) = self.files.get(&self.active) else {
            return false;
        };
        if self.expanded
            || slot.terminal_tab
            || slot.attempt.is_some()
            || slot.resume.is_some()
            || !slot.pane.read(cx).can_interrupt_navigation()
        {
            return false;
        }
        slot.pane.update(cx, FilePane::interrupt_navigation);
        true
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The Escape binding can run before the raw tab key handler.
        if Self::cancel_tab_capture(window, cx) || self.dismiss_sidebar(window, cx) {
            return;
        }
        if cx.stop_active_drag(window) || self.divider.is_some() {
            self.divider = None;
            cx.notify();
            return;
        }
        if self.interrupt_listing(cx) {
            window.focus(&self.focus, cx);
            return;
        }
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

    fn file_area(
        &self,
        aura: Option<&Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .size_full()
            .min_h_0()
            .min_w_0()
            .relative()
            .child(
                div()
                    .absolute()
                    .track_focus(&self.focus)
                    .key_context(WORKSPACE_CONTEXT),
            )
            .on_action(cx.listener(|w, _: &PreviousEntry, _, cx| {
                w.update_pane(cx, |p, cx| p.step_vertical(false, false, cx))
            }))
            .on_action(cx.listener(|w, _: &NextEntry, _, cx| {
                w.update_pane(cx, |p, cx| p.step_vertical(true, false, cx))
            }))
            .on_action(
                cx.listener(|w, _: &MarkRange, _, cx| w.update_pane(cx, FilePane::mark_range)),
            )
            .on_action(cx.listener(|w, _: &ExtendUp, _, cx| {
                w.update_pane(cx, |p, cx| p.step_vertical(false, true, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendDown, _, cx| {
                w.update_pane(cx, |p, cx| p.step_vertical(true, true, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendLeft, _, cx| {
                w.update_pane(cx, |p, cx| p.extend_side(false, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendRight, _, cx| {
                w.update_pane(cx, |p, cx| p.extend_side(true, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendHome, _, cx| {
                w.update_pane(cx, |p, cx| p.extend_selection(isize::MIN, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendEnd, _, cx| {
                w.update_pane(cx, |p, cx| p.extend_selection(isize::MAX, cx))
            }))
            .on_action(cx.listener(|w, _: &PageBack, _, cx| {
                w.update_pane(cx, |p, cx| p.page(false, false, cx))
            }))
            .on_action(cx.listener(|w, _: &PageForward, _, cx| {
                w.update_pane(cx, |p, cx| p.page(true, false, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendPageBack, _, cx| {
                w.update_pane(cx, |p, cx| p.page(false, true, cx))
            }))
            .on_action(cx.listener(|w, _: &ExtendPageForward, _, cx| {
                w.update_pane(cx, |p, cx| p.page(true, true, cx))
            }))
            .on_action(cx.listener(|w, _: &EntryMenu, win, cx| {
                w.update_pane(cx, |p, cx| p.open_context(win, cx))
            }))
            .on_action(
                cx.listener(|w, _: &FindFiles, win, cx| w.perform(menus::Item::Search, win, cx)),
            )
            .on_action(cx.listener(|w, _: &FirstItem, _, cx| {
                w.update_pane(cx, |p, cx| p.step(isize::MIN, cx))
            }))
            .on_action(cx.listener(|w, _: &LastItem, _, cx| {
                w.update_pane(cx, |p, cx| p.step(isize::MAX, cx))
            }))
            .on_action(
                cx.listener(|w, _: &OpenEntry, win, cx| w.perform(menus::Item::Open, win, cx)),
            )
            .on_action(cx.listener(|w, _: &OpenExternalEntry, _, cx| {
                w.update_pane(cx, FilePane::open_external);
            }))
            .on_action(
                cx.listener(|w, _: &ParentFolder, _, cx| w.update_pane(cx, FilePane::parent)),
            )
            .on_action(
                cx.listener(|w, _: &RefreshFolder, win, cx| {
                    w.perform(menus::Item::Refresh, win, cx)
                }),
            )
            .on_action(cx.listener(|w, _: &Mark, win, cx| w.perform(menus::Item::Mark, win, cx)))
            .on_action(cx.listener(|w, _: &MarkAll, win, cx| w.perform(menus::Item::All, win, cx)))
            .on_action(
                cx.listener(|w, _: &Measure, win, cx| w.perform(menus::Item::Measure, win, cx)),
            )
            .on_action(cx.listener(|w, _: &SizeMap, win, cx| w.perform(menus::Item::Map, win, cx)))
            .on_action(
                cx.listener(|w, _: &ScanDetails, win, cx| w.perform(menus::Item::Details, win, cx)),
            )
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
            .on_action(cx.listener(|w, _: &NextPane, win, cx| w.next_pane(win, cx)))
            .on_action(
                cx.listener(|w, _: &TogglePreview, win, cx| w.perform(menus::Item::Quick, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &ToggleHidden, win, cx| w.perform(menus::Item::Hidden, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &BranchView, win, cx| w.perform(menus::Item::Branch, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &BriefList, win, cx| w.perform(menus::Item::Brief, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &DetailedList, win, cx| {
                    w.perform(menus::Item::Detailed, win, cx)
                }),
            )
            .on_action(
                cx.listener(|w, _: &SwapPanes, win, cx| w.perform(menus::Item::Swap, win, cx)),
            )
            .on_action(cx.listener(|w, _: &LeftDrive, win, cx| w.open_drives(Some(0), win, cx)))
            .on_action(cx.listener(|w, _: &RightDrive, win, cx| w.open_drives(Some(1), win, cx)))
            .on_action(
                cx.listener(|w, _: &ActiveDrive, win, cx| w.perform(menus::Item::Drive, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &ViewFile, win, cx| w.perform(menus::Item::View, win, cx)),
            )
            .on_action(cx.listener(|w, _: &EntryProperties, win, cx| {
                w.perform(menus::Item::Properties, win, cx)
            }))
            .on_action(
                cx.listener(|w, _: &EditFile, win, cx| w.perform(menus::Item::Edit, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &CopyFile, win, cx| w.perform(menus::Item::Copy, win, cx)),
            )
            .on_action(cx.listener(|w, _: &CopyFilesToClipboard, win, cx| {
                w.copy_files_to_clipboard(win, cx)
            }))
            .on_action(cx.listener(|w, _: &PasteFiles, win, cx| w.paste_files(win, cx)))
            .on_action(
                cx.listener(|w, _: &MoveFile, win, cx| w.perform(menus::Item::Move, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &DeleteFile, win, cx| w.perform(menus::Item::Delete, win, cx)),
            )
            .on_action(cx.listener(|w, _: &DeleteFilePermanently, win, cx| {
                w.perform(menus::Item::DeletePermanently, win, cx)
            }))
            .on_action(
                cx.listener(|w, _: &NewFolder, win, cx| w.perform(menus::Item::Create, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &RenameEntry, win, cx| w.perform(menus::Item::Rename, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &RenameBatch, win, cx| w.perform(menus::Item::Batch, win, cx)),
            )
            .on_action(cx.listener(|w, _: &MainMenu, win, cx| w.first_menu(win, cx)))
            .on_action(cx.listener(|w, _: &ShortcutHelp, win, cx| {
                w.perform(menus::Item::Shortcuts, win, cx)
            }))
            .on_action(
                cx.listener(|w, _: &OpenPath, win, cx| w.perform(menus::Item::Path, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &FilterEntries, win, cx| {
                    w.perform(menus::Item::Filter, win, cx)
                }),
            )
            .on_action(cx.listener(|w, _: &ClearFilter, win, cx| {
                w.perform(menus::Item::ClearFilter, win, cx)
            }))
            .on_action(
                cx.listener(|w, _: &Bookmarks, win, cx| w.perform(menus::Item::Bookmarks, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &ChangeView, win, cx| {
                    w.perform(menus::Item::Workspace, win, cx)
                }),
            )
            .on_action(
                cx.listener(|w, _: &StartupView, win, cx| w.perform(menus::Item::Startup, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &TerminalColors, win, cx| {
                    w.perform(menus::Item::Colors, win, cx)
                }),
            )
            .on_action(cx.listener(|w, _: &NavigateLeft, _, cx| {
                w.update_pane(cx, |p, cx| p.navigate_side(false, cx))
            }))
            .on_action(cx.listener(|w, _: &NavigateRight, _, cx| {
                w.update_pane(cx, |p, cx| p.navigate_side(true, cx))
            }))
            .on_action(
                cx.listener(|w, _: &FindEntry, win, cx| w.perform(menus::Item::FindText, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &FindNext, win, cx| w.perform(menus::Item::Next, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &FocusCommand, win, cx| w.perform(menus::Item::Focus, win, cx)),
            )
            .on_action(cx.listener(|w, _: &LocalTerminal, win, cx| {
                w.perform(menus::Item::LocalShell, win, cx)
            }))
            .on_action(cx.listener(|w, _: &TerminalDispatch, win, cx| {
                w.perform(menus::Item::SendCommand, win, cx)
            }))
            .on_action(cx.listener(|w, _: &Dismiss, win, cx| w.dismiss(win, cx)))
            .child(if self.solo || self.active_pane(cx).activity_expanded(cx) {
                let mut visible = Layout::Pane(self.group(self.active));
                if let Some(preview) = &self.preview {
                    visible.split(self.group(self.active), preview.target, SplitAxis::Columns);
                }
                self.layout_view(&visible, None, aura, window, cx)
            } else {
                self.layout_view(
                    &self.layout,
                    self.divider_toolbar()
                        .then(|| self.toolbar(menus::Bar::Side, window, cx)),
                    aura,
                    window,
                    cx,
                )
            })
            .into_any_element()
    }
}

impl Workspace {
    fn window_header(&self, root: Div, window: &Window, cx: &Context<Self>) -> Div {
        root.child(self.menu_bar(window, cx))
            .children(updates::render_update_result(cx))
            .when(
                !self.expanded && self.settings.bars.top && self.has_toolbar(menus::Bar::Top),
                |d| d.child(self.toolbar(menus::Bar::Top, window, cx)),
            )
    }

    fn window_footer(&self, root: Div, window: &Window, cx: &Context<Self>) -> Div {
        root.when(
            self.settings.buttons && self.has_toolbar(menus::Bar::Bottom),
            |d| d.child(self.toolbar(menus::Bar::Bottom, window, cx)),
        )
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        icons::use_window_scale(window, cx);
        if cx.platform_info().is_mac() {
            self.sync_native_menu(window, cx);
        }
        let aura = itinavis_files_ui::workspace_background(window.viewport_size(), window, cx);
        self.window_areas.retain_groups(&self.groups);
        if self.files.is_empty() {
            let empty = self.empty_window(aura, window, cx);
            return if self.settings.command {
                commands::without_target(empty, cx)
            } else {
                empty.into_any_element()
            };
        }
        // Pinned commands belong to the title bar, even with the sidebar closed.
        self.ensure_library(window, cx);
        let command_bar = self
            .settings
            .command
            .then(|| self.bottom_command_bar(window, cx));
        let body = if self.expanded && self.shell().is_some() {
            self.terminal_tab_view(self.active, cx)
        } else {
            self.file_area(aura.as_ref(), window, cx)
        };
        let command_left = self.command_left.clone();
        let work_area = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(div().min_h_0().flex_1().child(body))
            .relative()
            .when_some(command_bar, |d, bar| d.child(commands::footer(bar, cx)))
            .child(
                canvas(
                    move |bounds, _, _| command_left.set(bounds.left()),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .map(|root| self.window_tab_events(root, cx))
            .when_some(aura, |d, image| {
                d.child(
                    img(image)
                        .object_fit(ObjectFit::Fill)
                        .id("workspace-aura")
                        .test_support()
                        .absolute()
                        .inset_0()
                        .size_full(),
                )
            })
            .on_modifiers_changed(cx.listener(Self::track_alt))
            .on_modifiers_changed(cx.listener(|w, e: &ModifiersChangedEvent, _, _| {
                if !e.modifiers.control {
                    w.ctrl_tab_cycle = None;
                }
            }))
            .on_action(cx.listener(|w, _: &NewTab, win, cx| {
                w.keyboard_tab(
                    menus::Item::New.for_layout(w.settings.legacy_pane_keys),
                    win,
                    cx,
                )
            }))
            .on_action(cx.listener(|w, _: &SplitFiles, win, cx| {
                w.keyboard_tab(
                    menus::Item::Columns.for_layout(w.settings.legacy_pane_keys),
                    win,
                    cx,
                )
            }))
            .on_action(cx.listener(|w, _: &CloseTab, win, cx| {
                w.perform(
                    menus::Item::CloseTab.for_layout(w.settings.legacy_pane_keys),
                    win,
                    cx,
                )
            }))
            .on_action(cx.listener(|w, _: &CloseFiles, win, cx| {
                w.perform(
                    menus::Item::Close.for_layout(w.settings.legacy_pane_keys),
                    win,
                    cx,
                )
            }))
            .on_action(
                cx.listener(|w, _: &NextTab, win, cx| w.cycle_tabs_with_modifiers(false, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &PreviousTab, win, cx| {
                    w.cycle_tabs_with_modifiers(true, win, cx)
                }),
            )
            .on_action(cx.listener(|w, _: &ReopenTab, win, cx| w.reopen_tab(win, cx)))
            .on_action(
                cx.listener(|w, _: &Connect, win, cx| w.perform(menus::Item::Servers, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &Operations, win, cx| {
                    w.perform(menus::Item::Transfers, win, cx)
                }),
            )
            .on_action(
                cx.listener(|w, _: &Preferences, win, cx| {
                    w.perform(menus::Item::Settings, win, cx)
                }),
            )
            .on_action(cx.listener(Self::alt_menu))
            .capture_key_down(cx.listener(Self::menu_keys))
            .when(self.floating_sidebar(), |d| {
                // Blank space and toolbar buttons need not take keyboard focus.
                // The panel, its popups and its toggle occlude this hitbox.
                d.capture_any_mouse_down(cx.listener(|w, _, win, cx| {
                    w.dismiss_sidebar(win, cx);
                }))
            })
            .map(|root| self.window_header(root, window, cx))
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
                    .flex()
                    .child(self.with_servers(work_area.into_any_element(), window, cx)),
            )
            .when_some(self.settings_error.as_ref(), |d, e| {
                d.child(format!("{} · {e}", label("settings.error")))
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
                                .accessibility_label(label("common.dismiss"))
                                .on_click(cx.listener(|w, _, _, cx| {
                                    w.notice = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .map(|root| self.window_footer(root, window, cx))
            .children(self.operations_panel(cx))
            .into_any_element()
    }
}

fn bind_keys(cx: &mut App) {
    terminal::bind_input_keys(cx);
    // Keep workspace navigation in a search tab, but leave editing and
    // result navigation (including Enter, arrows and F3) to the search.
    let search = Some(SEARCH_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("ctrl-tab", NextTab, search),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, search),
        KeyBinding::new("ctrl-t", NewTab, search),
        KeyBinding::new("ctrl-f", FindEntry, search),
        KeyBinding::new("alt-f7", FindFiles, search),
    ]);
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new("cmd-t", NewTab, search),
            KeyBinding::new("cmd-tab", NextTab, search),
            KeyBinding::new("cmd-shift-tab", PreviousTab, search),
            KeyBinding::new("cmd-f", FindEntry, search),
        ]);
    }
    let context = Some(WORKSPACE_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("f1", ShortcutHelp, context),
        KeyBinding::new("up", PreviousEntry, context),
        KeyBinding::new("shift-space", MarkRange, context),
        KeyBinding::new("shift-up", ExtendUp, context),
        KeyBinding::new("shift-down", ExtendDown, context),
        KeyBinding::new("shift-left", ExtendLeft, context),
        KeyBinding::new("shift-right", ExtendRight, context),
        KeyBinding::new("shift-home", ExtendHome, context),
        KeyBinding::new("shift-end", ExtendEnd, context),
        KeyBinding::new("pageup", PageBack, context),
        KeyBinding::new("pagedown", PageForward, context),
        KeyBinding::new("shift-pageup", ExtendPageBack, context),
        KeyBinding::new("shift-pagedown", ExtendPageForward, context),
        KeyBinding::new("shift-f10", EntryMenu, context),
        KeyBinding::new("alt-f7", FindFiles, context),
        KeyBinding::new("left", NavigateLeft, context),
        KeyBinding::new("right", NavigateRight, context),
        KeyBinding::new("down", NextEntry, context),
        KeyBinding::new("home", FirstItem, context),
        KeyBinding::new("end", LastItem, context),
        KeyBinding::new("enter", OpenEntry, context),
        KeyBinding::new(
            if cx.platform_info().is_mac() {
                "cmd-enter"
            } else {
                "ctrl-enter"
            },
            OpenExternalEntry,
            context,
        ),
        KeyBinding::new("backspace", ParentFolder, context),
        KeyBinding::new("f2", RenameEntry, context),
        KeyBinding::new("f3", ViewFile, context),
        KeyBinding::new("alt-enter", EntryProperties, context),
        KeyBinding::new("f4", EditFile, context),
        KeyBinding::new("f5", CopyFile, context),
        KeyBinding::new("f6", MoveFile, context),
        KeyBinding::new("shift-f6", RenameEntry, context),
        KeyBinding::new("f7", NewFolder, context),
        KeyBinding::new("f8", DeleteFile, context),
        KeyBinding::new("delete", DeleteFile, context),
        KeyBinding::new(
            if cx.platform_info().is_mac() {
                "cmd-alt-backspace"
            } else {
                "shift-delete"
            },
            DeleteFilePermanently,
            context,
        ),
        KeyBinding::new("escape", Dismiss, context),
        KeyBinding::new("alt-f1", LeftDrive, context),
        KeyBinding::new("alt-f2", RightDrive, context),
        KeyBinding::new("alt-d", ActiveDrive, context),
        KeyBinding::new("tab", NextPane, context),
        KeyBinding::new("insert", Mark, context),
        KeyBinding::new("space", Measure, context),
        KeyBinding::new("alt-left", GoBack, context),
        KeyBinding::new("alt-right", GoForward, context),
    ]);
    // Keep Control bindings available for existing keyboard layouts. On Mac
    // also bind the same translated shortcuts that the menus advertise.
    let mac = cx.platform_info().is_mac();
    let mut keys = Vec::new();
    macro_rules! command {
        ($key:literal, $action:expr) => {{
            keys.push(KeyBinding::new($key, $action, context));
            let mapped = itinavis::mac_binding($key);
            if mac && mapped != $key {
                keys.push(
                    KeyBinding::load(
                        &mapped,
                        Box::new($action),
                        Some(
                            KeyBindingContextPredicate::parse(WORKSPACE_CONTEXT)
                                .unwrap()
                                .into(),
                        ),
                        false,
                        None,
                        cx,
                    )
                    .expect("valid command shortcut"),
                );
            }
        }};
    }
    command!("ctrl-shift-l", ChangeView);
    command!("ctrl-alt-l", StartupView);
    command!("ctrl-shift-p", TerminalColors);
    command!("ctrl-r", RefreshFolder);
    command!("ctrl-c", CopyFilesToClipboard);
    command!("ctrl-v", PasteFiles);
    command!("ctrl-q", TogglePreview);
    command!("ctrl-m", RenameBatch);
    if mac || cx.platform_info().os == OperatingSystem::Windows {
        command!("ctrl-shift-.", ToggleHidden);
        // Native events can carry the shifted character without a Shift flag.
        // Map the physical period key through the current Windows layout.
        keys.push(
            KeyBinding::load(
                "ctrl->",
                Box::new(ToggleHidden),
                Some(
                    KeyBindingContextPredicate::parse(WORKSPACE_CONTEXT)
                        .unwrap()
                        .into(),
                ),
                true,
                None,
                cx,
            )
            .expect("valid shifted period shortcut"),
        );
        if mac {
            keys.push(KeyBinding::new("cmd->", ToggleHidden, context));
        }
    }
    command!("ctrl-b", BranchView);
    command!("ctrl-f1", BriefList);
    command!("ctrl-f2", DetailedList);
    command!("ctrl-t", NewTab);
    command!("ctrl-w", CloseTab);
    command!("ctrl-shift-t", SplitFiles);
    command!("ctrl-shift-w", CloseFiles);
    command!("ctrl-tab", NextTab);
    command!("ctrl-shift-tab", PreviousTab);
    command!("ctrl-alt-t", ReopenTab);
    command!("ctrl-u", SwapPanes);
    command!("ctrl-a", MarkAll);
    command!("ctrl-shift-s", SizeMap);
    command!("ctrl-shift-e", ScanDetails);
    command!("ctrl-f6", SortSize);
    command!("ctrl-f3", SortName);
    command!("ctrl-l", OpenPath);
    command!("ctrl-d", Bookmarks);
    command!("ctrl-f12", FilterEntries);
    command!("ctrl-f10", ClearFilter);
    command!("ctrl-f", FindEntry);
    command!("ctrl-g", FindNext);
    command!("ctrl-n", Connect);
    command!("ctrl-j", Operations);
    command!("ctrl-,", Preferences);
    command!("ctrl-down", FocusCommand);
    command!("ctrl-alt-p", LocalTerminal);
    command!("ctrl-shift-m", TerminalDispatch);
    cx.bind_keys(keys);
    if mac {
        bind_mac_application_keys(cx);
        let shell = Some(terminal::INPUT_CONTEXT);
        cx.bind_keys([
            KeyBinding::new("cmd-[", GoBack, context),
            KeyBinding::new("cmd-]", GoForward, context),
            KeyBinding::new("cmd-up", ParentFolder, context),
            KeyBinding::new("cmd-o", OpenEntry, context),
            KeyBinding::new("cmd-i", EntryProperties, context),
            KeyBinding::new("cmd-shift-n", NewFolder, context),
            KeyBinding::new("cmd-backspace", DeleteFile, context),
            KeyBinding::new("cmd-t", NewTab, shell),
            KeyBinding::new("cmd-w", CloseTab, shell),
            KeyBinding::new("cmd-shift-w", CloseFiles, shell),
            KeyBinding::new("cmd-shift-t", ReopenTab, shell),
            KeyBinding::new("cmd-alt-t", SplitFiles, shell),
            KeyBinding::new("cmd-alt-s", Connect, shell),
            KeyBinding::new("cmd-,", Preferences, shell),
            KeyBinding::new("cmd-j", Operations, shell),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new("alt", ToggleMenuWithAlt, None),
            KeyBinding::new("f10", MainMenu, context),
            KeyBinding::new("f10", MainMenu, search),
        ]);
    }
}

fn bind_mac_application_keys(cx: &mut App) {
    menus::bind_native_commands(cx);
    cx.bind_keys([
        KeyBinding::new("cmd-q", QuitItinavis, None),
        KeyBinding::new("cmd-m", MinimizeWindow, None),
    ]);
    // A key action runs inside the active window's update. Close windows
    // after dispatch so the originating window is also available.
    cx.on_action(|_: &QuitItinavis, cx| cx.defer(Workspace::quit_all));
    cx.on_action(|_: &MinimizeWindow, cx| {
        if let Some(window) = cx.active_window() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, win, _| win.minimize_window());
            });
        }
    });
}

fn workspace_options(bounds: WindowBounds, display_id: Option<DisplayId>) -> WindowOptions {
    let mut options = gpui_kit::component::TitleBar::window_options();
    if let Some(titlebar) = &mut options.titlebar {
        let title = administrator::window_title();
        titlebar.title = Some(title.into());
    }
    options.display_id = display_id;
    options.window_bounds = Some(bounds);
    options.window_min_size = Some(size(px(760.), px(480.)));
    options
}

fn main() {
    updates::run_helper();
    itinavis_network_tls::install();
    itinavis_viewer::run_plugin_host();
    let mut restart = administrator::incoming().unwrap_or_else(|_| std::process::exit(2));
    let launch = match restart.as_ref() {
        Some(restart) => restart.configure().map(|path| (path, None)),
        None => startup::configure(),
    };
    let (path, expected_update) = launch.unwrap_or_else(|error| {
        eprintln!("Itinavis [--portable | --workspace DIR] [--server ID | [--] FOLDER]\n{error}");
        std::process::exit(2)
    });
    let initial_error = startup::initialize_profile().err().map(|e| e.to_string());
    itinavis_plugins::registry();
    application().with_assets(icons::Icons).run(move |cx| {
        gpui_kit::init(cx);
        text_font::init(cx);
        icons::init(cx);
        bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let (bounds, display_id) = restart
            .as_ref()
            .and_then(|r| r.bounds(cx))
            .unwrap_or_else(|| tabs::initial_bounds(cx));
        let startup_window = tabs::StartupWindow::new(bounds);
        let options = workspace_options(startup_window.bounds, display_id);
        gpui_kit::open_window(options, cx, move |window, cx| {
            let folder = Location {
                source: Arc::new(LocalFiles),
                path,
            };
            cx.activate(true);
            let (workspace, acknowledge) = if let Some(restart) = restart.take() {
                restart.open(folder, window, cx)
            } else {
                (cx.new(|cx| Workspace::new(folder, window, cx)), None)
            };
            if let Some(error) = initial_error {
                workspace.update(cx, |w, _| w.settings_error = Some(error));
            }
            updates::check_at_startup(expected_update, cx);
            let closing = workspace.downgrade();
            window.on_window_should_close(cx, move |win, cx| {
                closing
                    .update(cx, |w, cx| w.request_exit(win, cx))
                    .unwrap_or(true)
            });
            let owner = workspace.downgrade();
            window.on_next_frame(move |win, cx| {
                startup_window.restore_after_first_frame(win, cx);
                if let Some(ack) = acknowledge {
                    let _ = owner.update(cx, |w, cx| {
                        w.resume_admin_open(win, cx);
                        if ack.ready().is_err() {
                            cx.quit();
                        }
                    });
                    return;
                }
                let _ = owner.update(cx, |w, cx| w.startup(win, cx));
            });
            workspace
        })
        .detach_and_log_err(cx);
    });
}
