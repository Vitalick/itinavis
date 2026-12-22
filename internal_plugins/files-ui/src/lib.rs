mod activity;
pub use activity::{Activities, ActivityKind};
#[cfg(windows)]
mod access;
mod address;
mod appearance;
mod icon_options;
pub use icon_options::{IconDetails, IconMode, IconOptions, IconRule, IconScale};
pub mod archive;
mod batch;
mod branch;
mod rename;
mod system_icons;
pub use system_icons::FileIcon;
mod design;
pub use design::FileDesign;
mod aura;
pub use address::directory;
pub use aura::workspace_background;
/// A labelled group shared by the search and batch rename forms.
fn form_section(title: String, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(cx.theme().table_row_border.opacity(0.85))
        .bg(cx.theme().background.opacity(0.74))
        .p_2()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
}

mod search;
mod shortcut;
pub use itinavis_ui_components::menu_panel;
pub use shortcut::menu_item;
mod columns;
pub use columns::{
    Column, ColumnSet, ColumnSettings, FileColors, FileLayout, PanePosition, SortKey, column_title,
    edit_column_settings,
};
mod drives;
pub use appearance::{
    DriveLabels, Fill, FolderSpace, Ink, PaneOptions, RowStyle, SelectionStyle, StatusFields,
    Weight,
};
pub use drives::{DriveStyle, system_places};
mod file_drag;
mod filter;
pub use file_drag::{DraggedFiles, DropSource, ExternalHover, FileDrag, FolderDrop};
pub use filter::FilterMode;
mod context;
#[cfg(target_os = "macos")]
pub use context::macos::finder_access_buttons;
mod navigation;
mod selection;
#[cfg(windows)]
mod shell_menu;
pub use navigation::Navigation;
#[cfg(test)]
mod tests;
mod usage;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::ButtonVariants,
        menu::{ContextMenuExt, PopupMenuItem},
    },
    prelude::FluentBuilder,
    *,
};
use itinavis::label;
use itinavis_analysis::{Scan, Snapshots};
use itinavis_files::{Entry, Kind, Location};
use itinavis_ui_components::Button;
use std::{
    collections::{HashSet, VecDeque},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub enum PaneEvent {
    #[cfg(windows)]
    AccessDenied(PathBuf),
    OpenActivity(Entity<FilePane>),
    Renamed(Location, Option<PathBuf>),
    CloseActivity,
    ExpandActivity,
    DropFiles(Box<FolderDrop>),
    Activate,
    FocusList,
    Reveal,
    Selection,
    OpenFile,
    OpenTrash,
    #[cfg(target_os = "macos")]
    OpenLocalTab(PathBuf),
    #[cfg(target_os = "macos")]
    Properties,
    Launch {
        file: Location,
        external: bool,
    },
    OpenPath,
    OpenServer(String),
    LocalTerminal(PathBuf),
    Bookmarks,
    CopyToClipboard,
    #[cfg(any(windows, target_os = "macos"))]
    CopyLocalFiles(ExternalPaths),
    #[cfg(windows)]
    DragLocalFiles(std::rc::Rc<DraggedFiles>),
    PasteFiles,
    Rename,
    ColumnsChanged,
    Command(PaneCommand),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaneCommand {
    View,
    Quick,
    Edit,
    Copy,
    Move,
    Create,
    Delete,
}

impl PaneCommand {
    fn available(self) -> bool {
        use itinavis_plugins::{Plugin, menu_action};
        match self {
            Self::View => menu_action(Plugin::Viewer, "View"),
            Self::Quick => menu_action(Plugin::Viewer, "Quick"),
            Self::Edit => menu_action(Plugin::Editor, "Edit"),
            Self::Copy => menu_action(Plugin::Transfers, "Copy"),
            Self::Move => menu_action(Plugin::Transfers, "Move"),
            Self::Delete => menu_action(Plugin::Transfers, "Delete"),
            Self::Create => menu_action(Plugin::Files, "Create"),
        }
    }
}

/// Outcome of the main directory listing, independent of sidebar and search errors.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ListingStatus {
    Pending,
    Ready,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Parent,
    Entry(usize),
}

type HeaderTools = Box<dyn Fn(&FilePane, &App) -> Option<AnyElement>>;

pub struct FilePane {
    folder: Location,
    header_tools: Option<HeaderTools>,
    activity: Option<activity::Job>,
    search_offline: bool,
    drives: drives::Drives,
    icon_rules: Vec<IconRule>,
    activities: Activities,
    side: navigation::Side,
    design: Option<FileDesign>,
    places_hidden: bool,
    entries: Vec<Entry>,
    hidden: Vec<Entry>,
    branch: Option<usize>,
    mask: filter::Mask,
    masks: VecDeque<(SharedString, FilterMode)>,
    filter_bar: Option<filter::Bar>,
    search_panel: Option<search::Panel>,
    selected: Option<Row>,
    active: bool,
    path_locked: bool,
    address: Option<address::Editor>,
    rename: Option<rename::Editor>,
    restore: Option<PanePosition>,
    scroll: UniformListScrollHandle,
    error: Option<String>,
    retry: Option<(Visit, Option<usize>, bool)>,
    load: Option<Load>,
    last_listing: ListingStatus,
    marked: HashSet<PathBuf>,
    gestures: selection::Gestures,
    cursor_menu: FocusHandle,
    marked_size: drives::MarkedSize,
    options: PaneOptions,
    columns: ColumnSettings,
    table: columns::Table,
    scan: Option<SizeJob>,
    sizes: usage::Measurements,
    snapshots: Snapshots,
    map: Option<usage::SizeMap>,
    partial: Option<usage::PartialScan>,
    history: VecDeque<Visit>,
    history_ix: usize,
    report: Option<String>,
    search: Option<(String, Option<u64>)>,
}

struct SizeJob {
    path: PathBuf,
    show_map: bool,
    scan: Scan,
    started: std::time::Instant,
    pending: usage::Pending,
}

#[derive(Clone)]
struct Visit {
    folder: Location,
    cursor: Option<PathBuf>,
    computer: bool,
}

impl Visit {
    fn new(folder: Location, cursor: Option<PathBuf>) -> Self {
        Self {
            folder,
            cursor,
            computer: false,
        }
    }

    fn parent(folder: &Location) -> Option<Self> {
        let child = if folder.path.parent().is_some() {
            folder
        } else {
            folder.source.archive_file()?
        };
        let parent = child.at(child.path.parent()?.to_owned());
        Some(Self::new(parent, Some(child.path.clone())))
    }
}

struct Load {
    branch: bool,
    _task: Task<()>,
    history_ix: Option<usize>,
    result: Option<search::Reveal>,
    lifetime: Arc<()>,
    remote: Option<Visit>,
}

/// Dropping the owner stops the provider at its next request boundary, even
/// when the worker is already running on the background executor.
fn listing_probe(lifetime: &Arc<()>) -> impl Fn() -> std::io::Result<()> + Send + use<> {
    let alive = Arc::downgrade(lifetime);
    move || {
        if alive.strong_count() == 0 {
            Err(std::io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    }
}

pub fn format_size(bytes: u64, exact: bool) -> String {
    if exact {
        return format!("{bytes} {}", label("units.byte"));
    }
    itinavis::sizes::Units::active().format(bytes)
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
    /// The workspace owns session actions. File panels provide a slot for them
    /// in each browser style, independent of the listing and the status line.
    pub fn set_header_tools(
        &mut self,
        tools: impl Fn(&FilePane, &App) -> Option<AnyElement> + 'static,
    ) {
        self.header_tools = Some(Box::new(tools));
    }

    fn header_tools(&self, cx: &App) -> Option<AnyElement> {
        self.header_tools.as_ref().and_then(|tools| tools(self, cx))
    }

    pub fn new(folder: Location, options: PaneOptions, cx: &mut Context<Self>) -> Self {
        Self::new_inner(folder, options, None, cx)
    }

    fn new_inner(
        folder: Location,
        options: PaneOptions,
        activity: Option<activity::Job>,
        cx: &mut Context<Self>,
    ) -> Self {
        let options = options.for_source(folder.host_entry().source.is_remote());
        #[cfg(all(windows, not(any(test, feature = "test-support"))))]
        if options.system_context_menu {
            shell_menu::preload();
        }
        let mut pane = Self {
            drives: drives::Drives::new(&folder.host_folder(), cx),
            icon_rules: Vec::new(),
            header_tools: None,
            activity,
            search_offline: false,
            activities: Activities::default(),
            folder,
            side: navigation::Side::default(),
            design: None,
            places_hidden: false,
            entries: Vec::new(),
            hidden: Vec::new(),
            branch: None,
            mask: Default::default(),
            masks: VecDeque::new(),
            filter_bar: None,
            search_panel: None,
            selected: None,
            active: true,
            path_locked: false,
            address: None,
            rename: None,
            restore: None,
            scroll: Default::default(),
            error: None,
            retry: None,
            load: None,
            last_listing: ListingStatus::Pending,
            options,
            columns: ColumnSettings::default(),
            table: columns::Table::default(),
            marked: Default::default(),
            gestures: Default::default(),
            cursor_menu: cx.focus_handle(),
            marked_size: Default::default(),
            scan: None,
            sizes: Default::default(),
            snapshots: Snapshots::default(),
            map: None,
            partial: None,
            history: VecDeque::new(),
            history_ix: 0,
            report: None,
            search: None,
        };
        if pane.activity.is_none() {
            pane.reload(cx);
        }
        pane
    }

    pub fn folder(&self) -> &Location {
        &self.folder
    }

    /// Keep the committed folder for rollback and operations. Show the pending
    /// destination in navigation controls as soon as its request starts.
    pub fn displayed_folder(&self) -> &Location {
        self.pending_visit()
            .map_or(&self.folder, |visit| &visit.folder)
    }

    pub fn displayed_path(&self) -> &Path {
        &self.displayed_folder().path
    }

    fn pending_visit(&self) -> Option<&Visit> {
        self.load.as_ref()?.remote.as_ref()
    }

    pub fn path_locked(&self) -> bool {
        self.path_locked
    }

    pub fn set_path_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        self.path_locked = locked;
        if locked
            && self
                .load
                .as_ref()
                .is_some_and(|job| job.history_ix != Some(self.history_ix))
            && !self.history.is_empty()
        {
            self.load = None;
            cx.emit(PaneEvent::Selection);
        }
        cx.notify();
    }

    fn blocked_by_lock(&mut self, target: &Location, cx: &mut Context<Self>) -> bool {
        if self.path_locked && !target.same_location(&self.folder) {
            self.error = Some(label("tabs.status.path_locked"));
            cx.notify();
            return true;
        }
        false
    }

    pub fn set_options(&mut self, options: PaneOptions, cx: &mut Context<Self>) {
        self.gestures = Default::default();
        let options = options.for_source(self.folder.host_entry().source.is_remote());
        #[cfg(all(windows, not(any(test, feature = "test-support"))))]
        if options.system_context_menu && !self.options.system_context_menu {
            shell_menu::preload();
        }
        let refilter = self.options.show_hidden != options.show_hidden
            || self.options.show_dots != options.show_dots
            || self.options.show_system != options.show_system;
        self.options = options;
        if self.on_parent() && !self.can_parent() {
            self.selected = (!self.entries.is_empty()).then_some(Row::Entry(0));
            self.scroll_to_cursor();
            cx.emit(PaneEvent::Selection);
        }
        if refilter
            && self
                .load
                .as_ref()
                .map_or(self.branch_view(), |job| job.branch)
        {
            self.start_listing(
                Visit::new(self.folder.clone(), self.current().map(|e| e.path.clone())),
                Some(self.history_ix),
                false,
                true,
                cx,
            );
            return;
        }
        if refilter {
            let cursor = self.current().map(|e| e.path.clone());
            let marked = !self.marked.is_empty();
            self.side.filter_columns(&self.mask, self.options);
            self.refilter(cursor.clone(), cx);
            // Moving a tab to a pane with stricter visibility must not silently
            // retarget the next file operation to the first visible file.
            if self.marked.is_empty()
                && (marked || cursor.as_ref() != self.current().map(|e| &e.path))
            {
                self.selected = self.can_parent().then_some(Row::Parent);
                self.scroll_to_cursor();
                self.preview_folder(cx);
                cx.emit(PaneEvent::Selection);
            }
            self.reveal_tree(true);
        } else {
            cx.notify();
        }
    }

    /// Keep a visible cursor in inactive panes without making them the operation source.
    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.active != active {
            self.active = active;
            self.reset_cursor_motion();
            if !active {
                self.gestures = Default::default();
            }
            cx.notify();
        }
    }

    pub fn ready(&self) -> bool {
        !self.is_activity()
            && self.load.is_none()
            && !self.history.is_empty()
            && !self.is_computer()
    }

    /// A failed navigation can leave a usable previous folder (`ready()`).
    /// Deriving Pending from the task lets cancellation restore the last outcome.
    pub fn listing_status(&self) -> ListingStatus {
        if self.load.is_some() {
            ListingStatus::Pending
        } else {
            self.last_listing
        }
    }

    pub fn current(&self) -> Option<&Entry> {
        if self.is_computer() || self.pending_visit().is_some() {
            return None;
        }
        let Row::Entry(ix) = self.selected? else {
            return None;
        };
        self.entries.get(ix)
    }

    pub fn on_parent(&self) -> bool {
        !self.is_computer() && self.pending_visit().is_none() && self.selected == Some(Row::Parent)
    }

    pub fn on_folder(&self) -> bool {
        self.ready()
            && !self.nested_map_selection()
            && self.current().is_some_and(|e| e.kind == Kind::Folder)
    }
    /// Creating in an empty listing still targets the current folder.
    pub fn can_create(&self) -> bool {
        self.writable()
            && self.ready()
            && (!self.on_parent() || self.entries.is_empty() || !self.marked.is_empty())
    }
    pub fn writable(&self) -> bool {
        !self.is_computer()
            && self.folder.source.publication() != itinavis_files::Publication::ReadOnly
    }
    pub fn has_selection(&self) -> bool {
        self.ready()
            && (!self.marked.is_empty()
                || (!self.nested_map_selection()
                    && self.current().is_some_and(|e| e.kind != Kind::Other)))
    }
    pub fn can_move(&self) -> bool {
        self.writable() && self.has_selection()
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
        self.interrupt_navigation(cx);
        if !self.ready() || self.nested_map_selection() {
            return;
        }
        if let Some(Row::Entry(i)) = self.selected {
            if self.entries[i].kind == Kind::Other {
                return;
            }
            self.toggle_mark(i);
            cx.emit(PaneEvent::Selection);
            cx.notify();
        }
    }
    pub fn mark_all(&mut self, cx: &mut Context<Self>) {
        self.interrupt_navigation(cx);
        if !self.ready() {
            return;
        }
        self.gestures = Default::default();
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
        self.refresh_marked();
        cx.emit(PaneEvent::Selection);
        cx.notify();
    }
    pub fn go_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.navigate(path, None, cx);
    }

    /// Drives, bookmarks and terminal paths refer to the real host, even inside a mount.
    pub fn go_to_host(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.navigate_to(Visit::new(self.folder.host_entry().at(path), None), cx);
    }

    /// Apply a linked navigation only if the tab still shows its original location.
    pub fn follow_folder(
        &mut self,
        previous: &Location,
        path: PathBuf,
        entries: Vec<Entry>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.ready()
            || self.path_locked
            || !Arc::ptr_eq(&previous.source, &self.folder.source)
            || previous.path != self.folder.path
            || entries
                .iter()
                .any(|e| e.path.parent() != Some(path.as_path()))
        {
            return false;
        }
        self.error = None;
        self.retry = None;
        self.accept_listing(Visit::new(self.folder.at(path), None), None, entries, cx);
        true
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
            self.report = Some(label("filter.no_match"));
            cx.notify();
        }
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
        if self.is_activity() {
            return;
        }
        if let Some(load) = &self.load
            && let Some(target) = &load.remote
        {
            self.load_directory(target.clone(), load.history_ix, cx);
            return;
        }
        if self.folder.source.local_staging() && !self.folder.source.is_remote() {
            system_icons::refresh_folder(&self.folder.path, cx);
        }
        if self.is_computer() {
            self.refresh_computer(cx);
            return;
        }
        self.refresh(self.current().map(|e| e.path.clone()), cx);
    }

    /// Refresh the current folder and focus a newly created or renamed entry if visible.
    pub fn reload_selecting(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.refresh(Some(path), cx);
    }

    fn refresh(&mut self, cursor: Option<PathBuf>, cx: &mut Context<Self>) {
        self.invalidate_sizes(&self.folder.clone(), cx);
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

    /// Archive indexing runs off the UI thread. Discard its result if the
    /// originating pane has since navigated elsewhere or started another load.
    pub fn enter_archive(&mut self, origin: &Location, root: Location, cx: &mut Context<Self>) {
        if self.ready()
            && self.folder.same_location(origin)
            && root
                .source
                .archive_file()
                .is_some_and(|file| file.same_storage(origin))
        {
            self.load_directory(Visit::new(root, None), None, cx);
        }
    }

    fn navigate(&mut self, path: PathBuf, cursor: Option<PathBuf>, cx: &mut Context<Self>) {
        self.navigate_to(Visit::new(self.folder.at(path), cursor), cx);
    }

    fn navigate_to(&mut self, target: Visit, cx: &mut Context<Self>) {
        let ix = (!self.history.is_empty()
            && !self.is_computer()
            && target.folder.same_location(&self.folder))
        .then_some(self.history_ix);
        self.load_directory(target, ix, cx);
    }

    // Both the next step and the jump list start at an in-flight history
    // destination. A slow listing must not make repeated clicks skip a visit.
    fn history_indices(&self, forward: bool) -> impl Iterator<Item = usize> + use<> {
        let entering = self.pending_visit().is_some()
            && self
                .load
                .as_ref()
                .is_some_and(|job| job.history_ix.is_none())
            && !self.history.is_empty();
        let current = self
            .load
            .as_ref()
            .and_then(|job| job.history_ix)
            .unwrap_or(self.history_ix + usize::from(entering));
        let indices = if forward && entering {
            0..0
        } else if forward {
            current + 1..self.history.len()
        } else {
            0..current
        };
        indices.map(move |i| if forward { i } else { current - 1 - i })
    }

    fn history_target(&self, forward: bool) -> Option<usize> {
        self.history_indices(forward).next()
    }

    pub fn history(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(ix) = self.history_target(forward) {
            self.visit_history(ix, cx);
        }
    }

    fn visit_history(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix == self.history_ix {
            if self.can_interrupt_navigation() {
                self.interrupt_navigation(cx);
            } else if self
                .load
                .as_ref()
                .and_then(|job| job.history_ix)
                .is_some_and(|target| target != ix)
            {
                self.load = None;
                cx.emit(PaneEvent::Selection);
                cx.notify();
            }
        } else if let Some(visit) = self.history.get(ix) {
            self.load_directory(visit.clone(), Some(ix), cx);
        }
    }

    fn accept_listing(
        &mut self,
        target: Visit,
        ix: Option<usize>,
        entries: Vec<Entry>,
        cx: &mut Context<Self>,
    ) {
        self.install_listing(target, ix, entries, None, cx);
    }

    fn reset_provider(&mut self) {
        // Column previews, gestures and in-progress measurements use provider-local paths.
        self.side.reset();
        self.gestures = Default::default();
        self.marked_size = Default::default();
        self.scan = None;
        self.partial = None;
        self.sizes = Default::default();
    }

    fn install_listing(
        &mut self,
        target: Visit,
        ix: Option<usize>,
        entries: Vec<Entry>,
        branch: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.last_listing = ListingStatus::Ready;
        // A descent in columns mode moves the current entries into a side column.
        let cursor = self.current().map(|e| e.path.clone());
        let switching = !Arc::ptr_eq(&self.folder.source, &target.folder.source);
        if switching {
            self.reset_provider();
        } else {
            self.prepare_columns(&target.folder.path);
        }
        self.branch = branch;
        if !self.folder.same_location(&target.folder) {
            self.reset_cursor_motion();
            self.sizes.leave(&target.folder.path);
        }
        if ix != Some(self.history_ix) {
            if let Some(current) = self.history.get_mut(self.history_ix) {
                current.cursor = cursor;
            }
            self.marked.clear();
            self.folder = target.folder;
            self.selected = self.can_parent().then_some(Row::Parent);
            self.history_ix =
                ix.unwrap_or_else(|| self.push_visit(Visit::new(self.folder.clone(), None)));
        }
        if let Some(job) = &mut self.scan {
            if self.folder.path.starts_with(&job.path) || job.path.starts_with(&self.folder.path) {
                job.show_map = false;
            } else {
                self.scan = None;
            }
        }
        self.map = None;
        self.report = None;
        self.invalidate_gallery();
        self.entries = entries;
        self.restore_sizes();
        self.hidden.clear();
        self.remember_drive(cx);
        self.finish_address(cx);
        self.refilter(target.cursor, cx);
        self.apply_position(cx);
        self.reveal_tree(false);
        if self.sizes.map_after_open.take().as_ref() == Some(&self.folder.path) {
            self.toggle_map(cx);
        }
    }

    pub fn can_interrupt_navigation(&self) -> bool {
        self.pending_visit().is_some()
    }

    /// Cancel only the tentative visit, keeping the visible folder, cursor and marks.
    pub fn interrupt_navigation(&mut self, cx: &mut Context<Self>) {
        let Some(visit) = self.pending_visit() else {
            return;
        };
        if self.history.is_empty() {
            self.retry = Some((visit.clone(), None, false));
            self.last_listing = ListingStatus::Failed;
            self.error = Some(label("status.cancelled"));
        }
        self.load = None;
        self.sizes.map_after_open = None;
        self.failed_address();
        cx.emit(PaneEvent::Selection);
        cx.notify();
    }

    fn loading_message(&self) -> Option<SharedString> {
        let target = self.pending_visit()?;
        Some(
            format!(
                "{} · {}",
                label("status.loading"),
                target.folder.navigation_label()
            )
            .into(),
        )
    }

    fn load_directory(&mut self, target: Visit, history_ix: Option<usize>, cx: &mut Context<Self>) {
        // Restoring tabs and automatic refreshes must not bring up UAC.
        let explicit = !self.history.is_empty() && history_ix != Some(self.history_ix);
        let branch = self.branch_view()
            && target.folder.same_location(&self.folder)
            && history_ix == Some(self.history_ix);
        self.start_listing(target, history_ix, explicit, branch, cx);
    }

    fn start_listing(
        &mut self,
        target: Visit,
        history_ix: Option<usize>,
        _explicit: bool,
        branch: bool,
        cx: &mut Context<Self>,
    ) {
        if self.is_activity() {
            return;
        }
        self.rename = None;
        if self.sizes.map_after_open.as_ref() != Some(&target.folder.path) {
            self.sizes.map_after_open = None;
        }
        if target.computer {
            self.enter_computer(history_ix, cx);
            return;
        }
        self.retry = None;
        if self.blocked_by_lock(&target.folder, cx) {
            return;
        }
        self.error = None;
        let source = target.folder.source.clone();
        let switching = !Arc::ptr_eq(&source, &self.folder.source);
        if !branch
            && !switching
            && let Some(entries) = self.side.take_child(&target.folder.path)
        {
            self.load = None;
            self.accept_listing(target, history_ix, entries, cx);
            return;
        }
        cx.emit(PaneEvent::Selection);
        let options = self.options;
        let remote = (switching || source.is_remote() || branch || self.branch_view())
            .then(|| target.clone());
        #[cfg(windows)]
        let local = target.folder.clone();
        let lifetime = Arc::new(());
        let check = listing_probe(&lifetime);
        let owner = Arc::downgrade(&lifetime);
        let job = cx.background_spawn(async move {
            let result = if branch {
                branch::collect(source.as_ref(), &target.folder.path, options, &check)
            } else {
                source
                    .list_checked(&target.folder.path, &check)
                    .map(|rows| (rows, 0))
            };
            (target, result)
        });
        // Replacing this foreground task cancels delivery even if LIST is still running.
        let task = cx.spawn(async move |pane, cx| {
            let (target, result) = job.await;
            #[cfg(windows)]
            let denied = _explicit && result.as_ref().is_err_and(|e| local.local_access_denied(e));
            #[cfg(windows)]
            let fallback = if result.is_err()
                && (local.source.as_ref() as &dyn std::any::Any).is::<itinavis_files::LocalFiles>()
            {
                cx.background_executor()
                    .spawn(async move { access::available_drive(&local.path) })
                    .await
            } else {
                None
            };
            let _ = pane.update(cx, |pane, cx| {
                if !pane
                    .load
                    .as_ref()
                    .is_some_and(|job| owner.as_ptr() == Arc::as_ptr(&job.lifetime))
                {
                    return;
                }
                let reveal = pane.load.take().and_then(|load| load.result);
                match result {
                    Ok((entries, skipped)) => {
                        pane.install_listing(
                            target,
                            history_ix,
                            entries,
                            branch.then_some(skipped),
                            cx,
                        );
                        if let Some(reveal) = reveal {
                            pane.finish_result(reveal, cx);
                        }
                    }
                    Err(error) => {
                        #[cfg(windows)]
                        if denied {
                            cx.emit(PaneEvent::AccessDenied(target.folder.path.clone()));
                        }
                        #[cfg(windows)]
                        if let Some((path, entries)) = fallback {
                            let failed = target.folder.navigation_label();
                            pane.accept_listing(
                                Visit::new(target.folder.at(path), None),
                                None,
                                entries,
                                cx,
                            );
                            pane.error = Some(format!("{failed} · {error}"));
                            cx.notify();
                            return;
                        }
                        pane.last_listing = ListingStatus::Failed;
                        pane.failed_address();
                        pane.error =
                            Some(format!("{} · {error}", target.folder.navigation_label()));
                        pane.retry = Some((target, history_ix, branch));
                        cx.emit(PaneEvent::Selection);
                        cx.notify();
                    }
                }
            });
        });
        self.load = Some(Load {
            branch,
            _task: task,
            history_ix,
            result: None,
            lifetime,
            remote,
        });
        cx.notify();
    }

    pub fn parent(&mut self, cx: &mut Context<Self>) {
        if self.is_computer() {
            self.history(false, cx);
        } else if let Some(parent) = Visit::parent(self.displayed_folder()) {
            if self.pending_visit().is_some()
                && parent.folder.same_location(&self.folder)
                && !self.history.is_empty()
            {
                self.interrupt_navigation(cx);
            } else {
                self.navigate_to(parent, cx);
            }
        } else if self.can_parent() {
            self.show_computer(cx);
        }
    }

    fn can_parent(&self) -> bool {
        let folder = self.displayed_folder();
        folder.path.parent().is_some()
            || folder.source.archive_file().is_some()
            || (self.options.parent_at_root && !folder.source.is_remote())
    }

    fn push_visit(&mut self, visit: Visit) -> usize {
        self.history.truncate(self.history_ix + 1);
        self.history.push_back(visit);
        if self.history.len() > 128 {
            self.history.pop_front();
        }
        self.history.len() - 1
    }

    fn root(&mut self, cx: &mut Context<Self>) {
        let folder = self.displayed_folder();
        let root = self.drives.root(&folder.path);
        if root != folder.path || self.is_computer() {
            self.navigate_to(Visit::new(folder.at(root.to_owned()), None), cx);
        }
    }

    fn has_parent_row(&self) -> bool {
        !self.history.is_empty()
            && (self.folder.path.parent().is_some()
                || self.folder.source.archive_file().is_some()
                || self.options.parent_at_root)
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
        self.interrupt_navigation(cx);
        self.gestures.reset_range();
        if self.selected.replace(row) != Some(row) {
            self.preview_folder(cx);
            cx.emit(PaneEvent::Selection);
        }
        self.scroll_to_cursor();
        cx.notify();
    }

    fn scroll_to_cursor(&self) {
        self.table.reveal.set(true);
        let ix = match self.selected {
            Some(Row::Entry(i)) => i + usize::from(self.has_parent_row()),
            _ => 0,
        };
        self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
    }

    pub fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.is_computer() {
            self.step_computer(delta, cx);
            return;
        }
        let offset = usize::from(self.can_parent());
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
        self.open_entry(false, cx);
    }

    pub fn open_external(&mut self, cx: &mut Context<Self>) {
        self.open_entry(true, cx);
    }

    fn app_bundle(&self, entry: &Entry) -> bool {
        cfg!(target_os = "macos")
            && entry.kind == Kind::Folder
            && (self.folder.source.as_ref() as &dyn std::any::Any)
                .is::<itinavis_files::LocalFiles>()
            && entry
                .path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("app"))
    }

    fn open_entry(&mut self, external: bool, cx: &mut Context<Self>) {
        if self.can_interrupt_navigation() {
            self.interrupt_navigation(cx);
            return;
        }
        if self.is_computer() {
            self.open_place(cx);
            return;
        }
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
            Kind::Folder if !(external && self.app_bundle(entry)) => {
                self.navigate(entry.path.clone(), None, cx)
            }
            Kind::File | Kind::Folder => cx.emit(PaneEvent::Launch {
                file: self.folder.at(entry.path.clone()),
                external,
            }),
            Kind::Other => {}
        }
    }

    fn parent_row(&self, folder: &Path, listing: bool, cx: &Context<Self>) -> AnyElement {
        let enabled = folder.parent().is_some() || (listing && self.can_parent());
        let selected = listing && self.on_parent();
        let help = label(
            if enabled && folder.parent().is_none() && self.folder.source.archive_file().is_none() {
                "drives.all"
            } else if enabled {
                "navigation.up"
            } else {
                "navigation.already_root"
            },
        );
        let hover = cx.theme().list_hover;
        let style = self.options.selection;
        let tile = listing && self.layout() != FileLayout::List;
        let folder = folder.to_owned();
        self.file_style(0, selected, false, cx)
            .id("parent-row")
            .test_support()
            .role(Role::ListBoxOption)
            .aria_selected(false)
            .when(selected, |d| d.aria_active_descendant())
            .aria_label(format!("[..] · {help}"))
            .tooltip(move |win, cx| {
                gpui_kit::component::tooltip::Tooltip::new(help.clone()).build(win, cx)
            })
            .h_8()
            .when(self.options.compact, |d| d.h_6())
            .when(listing, |d| d.min_h(self.min_row_height()))
            .w_full()
            .flex()
            .items_center()
            .map(|row| match self.design() {
                FileDesign::Classic => row.gap_2().px_3(),
                _ => row.gap_1().px_2(),
            })
            .when(!enabled, |d| d.text_color(cx.theme().muted_foreground))
            .when(tile, |d| {
                d.h_full().px_0().rounded_md().child(self.tile_content(
                    None,
                    "[..]".into(),
                    selected,
                    false,
                    cx,
                ))
            })
            .when(!tile, |d| {
                d.child(if self.design() == FileDesign::Classic {
                    Icon::new(IconName::ArrowUp).small()
                } else {
                    Icon::new(IconName::ArrowUp).size_4()
                })
                .child(
                    style
                        .name("[..]".into(), selected, false, false, cx)
                        .when_some(self.ink(selected, false, cx), |d, color| {
                            d.text_color(color)
                        }),
                )
                .when(!enabled, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .truncate()
                            .child(label("navigation.already_root")),
                    )
                })
            })
            .when(enabled, |d| {
                d.on_click(cx.listener(move |pane, event: &ClickEvent, _, cx| {
                    cx.emit(PaneEvent::Activate);
                    if listing && pane.folder.path == folder {
                        if event.modifiers().shift {
                            pane.extend_to(Row::Parent, cx);
                            return;
                        }
                        pane.gestures = Default::default();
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
            .map(|row| {
                itinavis_ui_components::motion::hover_fill(
                    row,
                    (enabled && !selected).then_some(hover),
                )
            })
            .into_any_element()
    }

    fn item_row(&self, ix: usize, cx: &Context<Self>) -> AnyElement {
        let Some(i) = ix.checked_sub(usize::from(self.has_parent_row())) else {
            return self.parent_row(&self.folder.path, true, cx);
        };
        let entry = &self.entries[i];
        let path = Arc::<Path>::from(entry.path.as_path());
        let selected = self.selected == Some(Row::Entry(i));
        let marked = self.marked.contains(&entry.path);
        let context_path = path.clone();
        let press_path = path.clone();
        let owner = cx.weak_entity();
        let hover = cx.theme().list_hover;
        let name = self.entry_name(&path, entry.kind == Kind::Folder);
        let drag_path = path.clone();
        let drag_owner = owner.clone();
        self.file_style(ix, selected, marked, cx)
            .id(path.clone())
            .test_support()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .role(Role::ListBoxOption)
            .aria_selected(marked || (selected && self.marked.is_empty()))
            .when(selected, |d| {
                d.aria_active_descendant().track_focus(&self.cursor_menu)
            })
            .when(marked, |d| {
                d.aria_description(label("settings.style.marked_row"))
            })
            .aria_label(name.clone())
            .when(self.options.compact, |d| d.h_6())
            .when(!self.options.compact, |d| d.h_8())
            .min_h(self.min_row_height())
            .flex()
            .items_center()
            .map(|d| {
                if self.layout() == FileLayout::List {
                    d.child(self.row_cells(entry, name, selected, marked, cx))
                } else {
                    d.h_full()
                        .rounded_md()
                        .tooltip({
                            let name = name.clone();
                            move |win, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(name.clone())
                                    .build(win, cx)
                            }
                        })
                        .child(self.tile_content(Some(entry), name, selected, marked, cx))
                }
            })
            .when(
                entry.kind == Kind::Folder
                    && self.writable()
                    && self.ready()
                    && !self.nested_map_selection(),
                |row| self.folder_drop(row, i, cx),
            )
            .when(
                entry.kind != Kind::Other
                    && self.ready()
                    && self.rename.is_none()
                    && !self.nested_map_selection(),
                |row| {
                    row.on_drag(FileDrag::default(), move |drag, _, _, cx| {
                        drag.start(&drag_owner, i, &drag_path, cx)
                    })
                    .external_drag_payload(|drag: &FileDrag, _, cx| {
                        drag.files()?
                            .native_paths(cx)
                            .map(ExternalDragPayload::Files)
                    })
                },
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |pane, e: &MouseDownEvent, win, cx| {
                    if pane
                        .entries
                        .get(i)
                        .is_none_or(|entry| entry.path != *press_path)
                    {
                        cx.stop_propagation();
                        return;
                    }
                    if pane.options.right_button_marks {
                        cx.stop_propagation();
                        pane.start_right(i, e.position, win, cx);
                    } else {
                        pane.focus_context(i, cx);
                        if pane.system_menu(Some(&press_path), win, cx) {
                            cx.stop_propagation();
                        }
                    }
                }),
            )
            .when(self.options.right_button_marks, |d| {
                d.on_mouse_move(cx.listener(move |pane, e: &MouseMoveEvent, _, cx| {
                    if e.pressed_button == Some(MouseButton::Right) {
                        pane.drag_right(i, cx);
                    }
                }))
            })
            .on_click(cx.listener(move |pane, event: &ClickEvent, _, cx| {
                if pane.entries.get(i).is_none_or(|e| e.path != *path) {
                    return;
                }
                cx.emit(PaneEvent::Activate);
                let toggle = event.modifiers().control
                    || (event.modifiers().platform && cx.platform_info().is_mac());
                if event.modifiers().shift {
                    if toggle {
                        pane.gestures.reset_range();
                    }
                    pane.extend_to(Row::Entry(i), cx);
                    return;
                }
                pane.gestures = Default::default();
                pane.select(i, cx);
                if toggle {
                    pane.mark(cx);
                } else if event.click_count() == 2 {
                    let launch = pane.current().is_some_and(|entry| {
                        pane.app_bundle(entry)
                            || (entry.kind == Kind::File && archive::app_image(&entry.path))
                    });
                    pane.open_entry(launch, cx);
                }
            }))
            .map(|row| {
                itinavis_ui_components::motion::hover_fill(
                    row,
                    (!selected && !marked).then_some(hover),
                )
            })
            .context_menu(move |menu, _, cx| {
                let Some(owner) = owner.upgrade() else {
                    return menu;
                };
                owner.update(cx, |pane, cx| pane.file_menu(menu, i, &context_path, cx))
            })
            .into_any_element()
    }

    fn file_menu(
        &mut self,
        mut menu: gpui_kit::component::menu::PopupMenu,
        i: usize,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> gpui_kit::component::menu::PopupMenu {
        if self.entries.get(i).is_none_or(|e| e.path != path) {
            return menu;
        }
        cx.emit(PaneEvent::Activate);
        self.select(i, cx);
        let path = Arc::<Path>::from(path);
        let marks = Arc::new(self.marked.clone());
        #[cfg(target_os = "linux")]
        {
            menu = self.desktop_actions(menu, Some(&path), cx);
        }
        // The context menu requests the system association even for archives.
        if self.entries[i].kind == Kind::File || self.app_bundle(&self.entries[i]) {
            let target = path.clone();
            let owner = cx.weak_entity();
            menu = menu.item(
                menu_item(label("common.open"), "Ctrl+Enter", None).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |p, cx| {
                        if p.current().is_some_and(|e| e.path == *target) {
                            p.open_external(cx);
                        }
                    });
                }),
            );
        }
        for (key, shortcut, action) in [
            ("files.rename", "F2", None),
            ("common.preview", "F3", Some(PaneCommand::View)),
            ("common.edit", "F4", Some(PaneCommand::Edit)),
            ("transfer.actions.copy_to", "", Some(PaneCommand::Copy)),
            ("transfer.actions.move_to", "", Some(PaneCommand::Move)),
            ("files.mkdir", "F7", Some(PaneCommand::Create)),
            ("common.delete", "F8", Some(PaneCommand::Delete)),
        ] {
            if action.is_some_and(|command| !command.available()) {
                continue;
            }
            let path = path.clone();
            let marks = marks.clone();
            let owner = cx.weak_entity();
            menu = menu.item(
                menu_item(label(key), shortcut, None)
                    .disabled(!self.command_enabled(action, &path))
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |p, cx| {
                            if p.current().is_some_and(|e| e.path == *path)
                                && p.marked == *marks
                                && p.command_enabled(action, &path)
                            {
                                cx.emit(action.map_or(PaneEvent::Rename, PaneEvent::Command));
                            }
                        });
                    }),
            );
        }
        #[cfg(any(windows, target_os = "macos"))]
        if self.folder.source.local_staging() && !self.folder.source.is_remote() {
            let owner = cx.weak_entity();
            let target = path.clone();
            let selection = marks.clone();
            if PaneCommand::Copy.available() {
                menu = menu.item(menu_item(label("common.copy"), "Ctrl+C", None).on_click(
                    move |_, _, cx| {
                        let _ = owner.update(cx, |p, cx| {
                            if p.marked == *selection {
                                p.copy_menu_files(&target, cx);
                            }
                        });
                    },
                ));
            }
            let target = path.clone();
            menu = menu.item(PopupMenuItem::new(label("properties.copy_path")).on_click(
                move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        target.to_string_lossy().into_owned(),
                    ))
                },
            ));
        }
        #[cfg(target_os = "macos")]
        {
            menu = self.mac_file_actions(menu, &path, &marks, cx);
        }
        if self.activities.in_tabs() && itinavis_plugins::enabled(itinavis_plugins::Plugin::Files) {
            let owner = cx.weak_entity();
            let target = path.clone();
            menu = menu.item(
                menu_item(label("batch.title"), "Ctrl+M", None)
                    .disabled(!self.can_batch_rename())
                    .on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |p, cx| {
                            if p.current().is_some_and(|e| e.path == *target) && p.marked == *marks
                            {
                                p.batch_rename(win, cx);
                            }
                        });
                    }),
            );
        }
        if self.entries[i].kind == Kind::Folder && ActivityKind::Space.enabled() {
            let owner = cx.weak_entity();
            let target = path.clone();
            let caption = if self.activities.in_tabs() {
                "usage.analysis.open_tab"
            } else {
                "usage.map.title"
            };
            menu = menu.item(
                PopupMenuItem::new(label(caption)).on_click(move |_, win, cx| {
                    let _ = owner.update(cx, |p, cx| {
                        if p.current().is_some_and(|e| e.path == *target) {
                            p.open_analysis(true, win, cx);
                        }
                    });
                }),
            );
        }
        if !self.folder.source.is_remote()
            && self.entries[i].kind == Kind::Folder
            && itinavis_plugins::enabled(itinavis_plugins::Plugin::LocalTerminal)
        {
            let owner = cx.weak_entity();
            menu = menu.item(
                PopupMenuItem::new(label("terminal.directory.here")).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |p, cx| {
                        if !p.folder.source.is_remote()
                            && p.current()
                                .is_some_and(|e| e.path == *path && e.kind == Kind::Folder)
                        {
                            cx.emit(PaneEvent::LocalTerminal(path.to_path_buf()));
                        }
                    });
                }),
            );
        }
        let owner = cx.weak_entity();
        menu.separator()
            .item(
                menu_item(label("common.refresh"), "Ctrl+R", None).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, FilePane::reload);
                }),
            )
    }

    fn command_enabled(&self, action: Option<PaneCommand>, path: &Path) -> bool {
        if action.is_some_and(|command| !command.available()) {
            return false;
        }
        match action {
            None => {
                self.writable()
                    && self.has_single_selection()
                    && (self.marked.is_empty() || self.marked.contains(path))
            }
            Some(PaneCommand::View | PaneCommand::Quick) => {
                self.selected_file_path().is_some() || self.on_folder()
            }
            Some(PaneCommand::Edit) => self.selected_file_path().is_some(),
            Some(PaneCommand::Create) => self.can_create(),
            Some(PaneCommand::Copy) => self.has_selection(),
            Some(PaneCommand::Move | PaneCommand::Delete) => self.can_move(),
        }
    }

    fn listing(&self, cx: &Context<Self>) -> Div {
        let listing = div().flex_1().min_h_0().min_w_0().overflow_hidden();
        let Some(message) = self.loading_message() else {
            return listing.child(container_query(cx.processor(
                |pane, size: Size<Pixels>, window, cx| pane.render_listing(size, window, cx),
            )));
        };
        // Mount only the pending folder, never actionable rows from the
        // previous one. The compact horizontal layout also fits short splits.
        listing.flex().items_center().justify_center().px_3().child(
            div()
                .id("remote-listing-progress")
                .test_support()
                .role(Role::Status)
                .aria_label(message.clone())
                .flex()
                .min_w_0()
                .max_w_full()
                .items_center()
                .gap_3()
                .text_color(cx.theme().foreground)
                .text_sm()
                .child(gpui_kit::component::spinner::Spinner::new())
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_ellipsis_middle()
                        .child(message),
                )
                .child(
                    Button::new("cancel-remote-listing")
                        .small()
                        .label(label("common.cancel"))
                        .on_click(cx.listener(|pane, _, _, cx| pane.interrupt_navigation(cx))),
                ),
        )
    }
}

impl FilePane {
    fn body(&self, size: Size<Pixels>, window: &Window, cx: &Context<Self>) -> Div {
        if let Some(view) = self.activity_body(cx) {
            return view;
        }
        // A horizontal split may leave little more than two file rows. Keep
        // access to mounted volumes and the address on one line when possible.
        let progress = self.scan.is_some() || self.partial.is_some() || self.report.is_some();
        let removal = self.drives.removal_message();
        let alerts = usize::from(self.branch_view())
            + usize::from(self.error.is_some())
            + usize::from(removal.is_some())
            + usize::from(self.filter_bar.is_some() && !self.is_computer())
            + usize::from(progress);
        let panel_height = self.result_panel_height(size.height, window);
        let height = (size.height - panel_height) / window.rem_size() - 2. * alerts as f32;
        let compact = height < 12.;
        let design = self.design();
        let width = size.width / window.rem_size();
        let finder = design == FileDesign::Finder;
        let tall_sidebar = matches!(design, FileDesign::Finder | FileDesign::Places);
        let places = design != FileDesign::Classic && self.places_available(width, compact);
        let sidebar = places && !self.places_hidden;
        let mut options = self.options;
        if design != FileDesign::Classic {
            // The places list and the toolbar picker replace the classic drive strip.
            // Keep its popup anchor for Alt+D and pane-specific drive shortcuts.
            options.drive_selector = false;
            options.drive_bar = false;
        }
        if height < 4.5 {
            options.drive_selector = false;
            options.drive_bar = false;
            options.show_path = false;
        }
        if self.address.is_some() || self.has_header_menu() {
            options.show_path = true;
        }
        let share = compact && options.show_path && self.address.is_none();
        let status = (options.status_bar
            && !compact
            && !self.is_computer()
            && self.pending_visit().is_none())
        .then(|| self.item_status())
        .flatten();
        let panel = div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .text_sm()
            .children(self.gestures.hold_progress())
            .when(self.options.right_button_marks, |d| {
                d.on_mouse_up(
                    MouseButton::Right,
                    cx.listener(|p, _, _, cx| p.finish_right(cx)),
                )
                .on_mouse_up_out(
                    MouseButton::Right,
                    cx.listener(|p, _, _, cx| p.finish_right(cx)),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(PaneEvent::Activate)),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .min_w_0()
                    .when(!share, |d| d.flex_col())
                    .when(
                        design == FileDesign::Classic
                            || compact
                            || !options.show_path
                            || self.address.is_some(),
                        |d| {
                            d.child(
                                self.drive_header(options, cx)
                                    .when(share, |d| d.max_w(relative(0.38))),
                            )
                        },
                    )
                    .when(design == FileDesign::Classic && options.show_path, |d| {
                        d.child(self.navigation_header(cx).when(share, |d| d.h_8().flex_1()))
                    }),
            )
            .when(design != FileDesign::Classic, |d| {
                let available = width - if sidebar && tall_sidebar { 12.5 } else { 0. };
                d.child(self.browser_header(available, places, compact, options.show_path, cx))
            })
            .when_some(self.branch, |d, n| d.child(self.branch_bar(n, cx)))
            .when_some(
                self.rename.as_ref().and_then(|r| r.error.clone()),
                |d, message| {
                    d.child(
                        div()
                            .id("rename-error")
                            .test_support()
                            .role(Role::Alert)
                            .text_color(cx.theme().danger)
                            .px_3()
                            .py_1()
                            .child(message),
                    )
                },
            )
            .children(
                [
                    removal.map(|msg| ("removal-error", msg, false)),
                    self.error.as_ref().map(|error| {
                        (
                            "listing-error",
                            format!("{} · {error}", label("status.failed")),
                            self.retry.is_some(),
                        )
                    }),
                ]
                .into_iter()
                .flatten()
                .map(|(id, message, retry)| {
                    div()
                        .id(id)
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(message.clone())
                        .px_3()
                        .py_1()
                        .text_color(cx.theme().danger)
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().flex_1().min_w_0().truncate().child(message.clone()))
                        .when(retry, |d| {
                            d.child(
                                Button::new("retry-listing")
                                    .small()
                                    .ghost()
                                    .label(label("drives.retry"))
                                    .on_click(cx.listener(|pane, _, _, cx| {
                                        if let Some((visit, ix, branch)) = pane.retry.take() {
                                            pane.start_listing(visit, ix, true, branch, cx);
                                        }
                                    })),
                            )
                        })
                        .tooltip(move |win, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(message.clone())
                                .build(win, cx)
                        })
                }),
            )
            .children(self.activities.embedded_picker())
            .when_some(
                self.filter_row(width - if sidebar && tall_sidebar { 12.5 } else { 0. }, cx),
                |d, row| d.child(row),
            )
            .when_some(self.result_panel(panel_height, cx), |d, panel| {
                d.child(panel)
            })
            .child(self.content(sidebar && !tall_sidebar, cx))
            .when_some(
                self.map.as_ref().filter(|_| self.pending_visit().is_none()),
                |d, map| d.child(map.render(self, cx)),
            )
            .when(
                finder && options.show_path && (!compact || self.address.is_some()),
                |d| d.child(self.finder_path(cx)),
            )
            .when(!self.is_computer() && (status.is_some() || progress), |d| {
                d.child(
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
                        .when_some(status, |d, status| d.child(status))
                        .when_some(self.scan.as_ref(), |d, job| {
                            let path = job.path.clone();
                            let name = self.entry_name(&job.path, true);
                            let method = job.scan.method();
                            let text = if method == itinavis_analysis::ScanMethod::SshDu {
                                format!("{} · {name}", label("usage.method.du"))
                            } else {
                                let prefix = usage::method_label(method)
                                    .map(|s| match usage::scan_reason(job.scan.notes()) {
                                        Some(reason) => format!("{s} · {reason} · "),
                                        None => format!("{s} · "),
                                    })
                                    .unwrap_or_default();
                                format!(
                                    "{prefix}{name} · {} · {}",
                                    label("usage.scanning"),
                                    job.scan.progress().files
                                )
                            };
                            d.child(usage::scan_note("size-scan-summary", text, cx))
                                .child(
                                    Button::new("stop-scan")
                                        .small()
                                        .ghost()
                                        .label(label("common.cancel"))
                                        .on_click(cx.listener(move |pane, _, _, cx| {
                                            pane.stop_measurement(&path, cx)
                                        })),
                                )
                        })
                        .when_some(self.partial.as_ref(), |d, partial| {
                            d.child(partial.button(cx))
                        })
                        .when_some(self.report.clone(), |d, r| {
                            d.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .id("pane-report")
                                    .child(r.clone())
                                    .tooltip(move |win, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(r.clone())
                                            .build(win, cx)
                                    }),
                            )
                        }),
                )
            });
        let body = if tall_sidebar && sidebar {
            div()
                .size_full()
                .flex()
                .items_stretch()
                .text_sm()
                .child(self.places_sidebar(cx))
                .child(panel.flex_1())
        } else {
            panel
        };
        #[cfg(any(target_os = "linux", target_os = "macos", test))]
        let body = self.desktop_drive_popup(body, cx);
        body
    }
}

impl Render for FilePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_gallery(cx);
        // A restored tab can already have a mask before the first frame.
        if !self.mask.is_empty() && self.filter_bar.is_none() && !self.is_computer() {
            self.init_filter(window, cx);
        }
        container_query(cx.processor(|pane, size, window, cx| pane.body(size, window, cx)))
    }
}
