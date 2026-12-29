//! State and initialization of a single Itinavis window.
use super::*;
use crate::quick_view::QuickView;

mod file_area;
mod panes;
mod render;

pub(crate) struct Workspace {
    pub(crate) handle: AnyWindowHandle,
    pub(crate) after_restart: Option<administrator::Target>,
    pub(crate) drag_origin: Option<std::rc::Rc<itinavis_files_ui::DraggedFiles>>,
    pub(crate) file_drop_target: Option<transfer::FileDropTarget>,
    pub(crate) layout: Layout,
    pub(crate) files: BTreeMap<tabs::TabId, FileSlot>,
    pub(crate) groups: BTreeMap<PaneId, tabs::Group>,
    pub(crate) ratios: BTreeMap<PaneId, f32>,
    pub(crate) closed: std::collections::VecDeque<tabs::ClosedTab>,
    pub(crate) recent: Vec<tabs::TabId>,
    pub(crate) ctrl_tab_cycle: Option<tabs::TabCycle>,
    pub(crate) cycling_panes_from_terminal: bool,
    pub(crate) secondary_window: bool,
    pub(crate) window_areas: tabs::WindowAreas,
    pub(crate) restored: bool,
    pub(crate) placement: Option<tabs::WindowPlacement>,
    pub(crate) pending_save: Option<Task<()>>,
    pub(crate) pending_placement: Option<Task<()>>,
    pub(crate) layout_writer: tabs::LayoutWriter,
    pub(crate) layout_finished: bool,
    pub(crate) closed_windows: Vec<tabs::SavedLayout>,
    pub(crate) layout_epoch: usize,
    pub(crate) divider: Option<tabs::DividerDrag>,
    pub(crate) hovered_divider: Option<PaneId>,
    pub(crate) active: PaneId,
    pub(crate) next_id: PaneId,
    pub(crate) preview: Option<QuickView>,
    pub(crate) viewer: Arc<Viewer>,
    pub(crate) focus: FocusHandle,
    pub(crate) settings: Settings,
    pub(crate) menus: menus::MenuState,
    pub(crate) activities: itinavis_files_ui::Activities,
    pub(crate) command_dispatch: Option<Entity<terminal::Dispatch>>,
    pub(crate) command_library: Option<Entity<terminal::Library>>,
    pub(crate) command_left: std::rc::Rc<std::cell::Cell<Pixels>>,
    pub(crate) tab_popup: Option<tabs::TabPopup>,
    pub(crate) mode: view::WorkMode,
    pub(crate) solo: bool,
    pub(crate) settings_error: Option<String>,
    pub(crate) transfers: transfer::Transfers,
    pub(crate) editor: Option<Entity<editor::Documents>>,
    pub(crate) linked: Option<linked::Pair>,
    pub(crate) notice: Option<String>,
    pub(crate) connecting: bool,
    pub(crate) sudo_opening: std::collections::HashSet<EntityId>,
    pub(crate) servers: Option<Entity<remote::Manager>>,
    pub(crate) server_store: remote::ServerStore,
    pub(crate) enter_host: Entity<InputState>,
    pub(crate) enter_host_error: Option<&'static str>,
    pub(crate) pending_quick_connect: Option<Entity<remote::PendingQuickConnect>>,
    pub(crate) server_view: remote::ServerView,
    pub(crate) plugin_sections: Vec<remote::PluginSection>,
    pub(crate) server_focus: FocusHandle,
    pub(crate) server_dialog_return: Option<Subscription>,
    pub(crate) server_queue: std::collections::VecDeque<remote::Request>,
    pub(crate) expanded: bool,
    pub(crate) local: Location,
    pub(crate) start_page: Option<startup::StartPage>,
}

impl Workspace {
    pub(crate) fn new(folder: Location, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::open_workspace(folder, false, window, cx)
    }

    pub(crate) fn open_workspace(
        folder: Location,
        secondary_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::init_workspace(folder, secondary_window, false, window, cx)
    }

    pub(crate) fn init_workspace(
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
                workspace.cycling_panes_from_terminal = false;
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
            cycling_panes_from_terminal: false,
            secondary_window,
            window_areas: Default::default(),
            restored: false,
            placement: tabs::WindowPlacement::capture(window, cx),
            pending_save: None,
            pending_placement: None,
            layout_writer: Default::default(),
            layout_finished: false,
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
            enter_host: Self::enter_host_input(window, cx),
            enter_host_error: None,
            pending_quick_connect: None,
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

    pub(crate) fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_error = self.settings.save().err().map(|e| e.to_string());
        if self.settings_error.is_none() {
            self.share_settings(cx);
        }
        cx.refresh_windows();
    }
}

pub(crate) fn workspace_options(
    bounds: WindowBounds,
    display_id: Option<DisplayId>,
) -> WindowOptions {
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
