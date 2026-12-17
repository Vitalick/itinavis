//! A bounded view of a scan. Navigation rechecks paths on the live source.
use super::*;
use gpui_kit::component::{
    WindowExt,
    input::{Textarea, TextareaState},
    menu::PopupMenuItem,
    tooltip::Tooltip,
};
use itinavis_analysis::{Node, Report, ScanMethod};
use itinavis_ui_components::DropdownMenu;
use std::{collections::HashMap, fmt::Write as _};

mod layout;
mod open;
mod preview;
pub(super) use preview::Measurements;
mod scan;
mod search;
mod space;
mod traversal;
pub(crate) use space::SpaceAnalysis;
pub(super) use traversal::Pending;
#[cfg(test)]
mod tests;

use layout::{MAX_DEPTH, Region, Target, Tile};

pub(super) fn method_label(method: ScanMethod) -> Option<String> {
    Some(label(match method {
        ScanMethod::Standard => return None,
        ScanMethod::SshDu => "usage.method.du",
        ScanMethod::SshFind => "usage.method.find",
        ScanMethod::Sftp => "usage.method.sftp",
    }))
}

pub(super) fn failure_label(reason: itinavis_files::ScanFailure) -> String {
    use itinavis_files::ScanFailure::*;
    label(match reason {
        Unreported => "usage.reason.unreported",
        MissingPluginSupport => "usage.reason.missing_plugin_support",
        Elevated => "usage.reason.elevated",
        InvalidPath => "usage.reason.invalid_path",
        Rejected => "usage.reason.rejected",
        Transport => "usage.reason.transport",
        Timeout => "usage.reason.timeout",
        TooLarge => "usage.reason.too_large",
        Incomplete => "usage.reason.incomplete",
        Permission => "usage.reason.permission",
        MissingCommand => "usage.reason.missing_command",
        UnsupportedOptions => "usage.reason.unsupported_options",
        CommandFailed => "usage.reason.command_failed",
        InvalidOutput => "usage.reason.invalid_output",
        RootMismatch => "usage.reason.root_mismatch",
        RootChanged => "usage.reason.root_changed",
        RootUnavailable => "usage.reason.root_unavailable",
        UnsupportedQuery => "usage.reason.unsupported_query",
        Encoding => "usage.reason.encoding",
        MissingFile => "usage.reason.missing_file",
        EntryLimit => "usage.reason.entry_limit",
        PathLimit => "usage.reason.path_limit",
        MissingFind => "usage.reason.missing_find",
        MissingDu => "usage.reason.missing_du",
        MissingGrep => "usage.reason.missing_grep",
        MissingHelper => "usage.reason.missing_helper",
    })
}

pub(super) fn scan_note(id: &'static str, text: String, cx: &App) -> impl IntoElement + use<> {
    div()
        .id(id)
        .role(Role::Status)
        .min_w_0()
        .max_w_full()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .truncate()
        .child(text.clone())
        .tooltip(move |win, cx| Tooltip::new(text.clone()).build(win, cx))
}

pub(super) fn scan_reason(notes: itinavis_analysis::ScanNotes) -> Option<String> {
    if notes.cached_branches {
        return Some(label("usage.method.cached"));
    }
    if let Some(reason) = notes.find
        && Some(reason) == notes.du
    {
        return Some(format!("du, find - {}", failure_label(reason)));
    }
    let mut parts = Vec::new();
    if let Some(reason) = notes.du {
        parts.push(format!("du - {}", failure_label(reason)));
    }
    if let Some(reason) = notes.find {
        parts.push(format!("find - {}", failure_label(reason)));
    }
    if notes.detailed {
        parts.push(label("usage.method.detailed"));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn grouped_bytes(bytes: u64, russian: bool) -> String {
    let digits = bytes.to_string();
    let mut text = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(if russian { ' ' } else { ',' });
        }
        text.push(c);
    }
    let unit = if russian {
        match (bytes % 10, bytes % 100) {
            (_, 11..=14) => "байт",
            (2..=4, _) => "байта",
            _ => "байт",
        }
    } else if bytes == 1 {
        "byte"
    } else {
        "bytes"
    };
    format!("{text} {unit}")
}

fn map_size(bytes: u64) -> String {
    let exact = grouped_bytes(bytes, gpui_kit::component::locale().starts_with("ru"));
    if bytes < 1024 {
        return exact;
    }
    let units = match itinavis::sizes::Units::active() {
        itinavis::sizes::Units::Bytes => itinavis::sizes::Units::Binary,
        units => units,
    };
    format!("{} ({exact})", units.format(bytes))
}

pub(super) struct SizeMap {
    report: Arc<Report>,
    root: usize,
    visible: Vec<usize>,
    filtered: HashMap<usize, Vec<usize>>,
    visibility: (bool, bool, bool),
    unknown: HashMap<usize, u64>,
    zoom: Vec<Region>,
    depth: u8,
    selected: Selection,
    opening: Option<Task<()>>,
}

#[derive(Clone, Copy)]
enum Selection {
    List,
    Tile(Target),
    // A changed filter must not silently retarget a file command.
    Filtered,
}

// Both the embedded preview and detached analyses use exactly the same tile
// geometry and hit testing. Only the preview may change the live file cursor.
trait TileHost: Sized + 'static {
    fn map(&self) -> Option<&SizeMap>;
    fn map_mut(&mut self) -> Option<&mut SizeMap>;
    fn show_result(&mut self, id: usize, cx: &mut Context<Self>) -> bool;
    fn tile_hint(&self, tile: Tile) -> String;
    fn click_tile(
        &mut self,
        target: Target,
        double: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    );
}

impl TileHost for FilePane {
    fn map(&self) -> Option<&SizeMap> {
        self.map.as_ref()
    }

    fn map_mut(&mut self) -> Option<&mut SizeMap> {
        self.map.as_mut()
    }

    fn show_result(&mut self, id: usize, cx: &mut Context<Self>) -> bool {
        if !self.ready() {
            return false;
        }
        self.open_tile(id, false, cx);
        true
    }

    fn tile_hint(&self, tile: Tile) -> String {
        self.map.as_ref().map_or_else(String::new, |map| {
            map.tooltip(tile, |path| self.path_label(&self.folder.path.join(path)))
        })
    }

    fn click_tile(&mut self, target: Target, double: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.pick_tile(target, double, cx)
    }
}

pub(super) struct PartialScan {
    root: PathBuf,
    report: Arc<Report>,
}

impl PartialScan {
    fn new(path: &Path, report: &Arc<Report>, id: usize) -> Option<Self> {
        if report.progress.skipped == 0 || report.nodes.get(id).is_some_and(|node| node.complete) {
            return None;
        }
        // The issue sample describes the whole original scan, even in a subtree.
        let depth = if id == 0 {
            0
        } else {
            report.relative_path(id).components().count()
        };
        let root = path.ancestors().nth(depth)?.to_owned();
        Some(Self {
            root,
            report: report.clone(),
        })
    }

    pub(super) fn button(&self, cx: &Context<FilePane>) -> Button {
        Button::new("scan-details")
            .ghost()
            .small()
            .icon(assets::IconName::TriangleAlert)
            .label(format!(
                "{} · {}…",
                label("usage.scan.skipped"),
                self.report.progress.skipped
            ))
            .tooltip(format!(
                "{}  {}",
                label("usage.scan.details"),
                itinavis::shortcut("Ctrl+Shift+E")
            ))
            .on_click(cx.listener(|pane, _, win, cx| pane.scan_details(win, cx)))
    }
}

fn display_path(source: &dyn itinavis_files::FileSource, path: &Path) -> SharedString {
    if source.virtual_directories() {
        source.display_path(path).into()
    } else if source.is_remote() {
        source.display_path(path).replace('\\', "/").into()
    } else {
        path.to_string_lossy().into()
    }
}

impl FilePane {
    pub(super) fn path_label(&self, path: &Path) -> SharedString {
        display_path(self.folder.source.as_ref(), path)
    }

    /// Show the last partial scan's skipped count and available path errors.
    pub fn scan_details(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(partial) = &self.partial else { return };
        Self::show_issues(
            &partial.report,
            &partial.root,
            |p| self.path_label(p),
            window,
            cx,
        );
    }

    fn show_issues(
        report: &Report,
        root: &Path,
        display: impl Fn(&Path) -> SharedString,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut text = display(root).to_string();
        let issues = &report.issues;
        let skipped = report.progress.skipped;
        if issues.is_empty() {
            text.push_str("\n\n");
            text.push_str(&label("usage.scan.no_paths"));
        } else {
            if skipped > issues.len() as u64 {
                let _ = write!(text, "\n{} · {}", label("usage.scan.sample"), issues.len());
            }
            for issue in issues {
                let _ = write!(text, "\n\n{}\n{}", display(&issue.path), issue.error);
            }
        }
        let title = format!("{} · {}", label("usage.partial"), skipped);
        let details = cx.new(|cx| TextareaState::new(window, cx).rows(9).default_value(text));
        window.open_dialog(cx, move |dialog, _, _| {
            dialog.title(title.clone()).child(
                Textarea::new(&details)
                    .aria_label(label("usage.scan.details"))
                    .readonly(true),
            )
        });
    }

    pub(super) fn nested_map_selection(&self) -> bool {
        self.map.as_ref().is_some_and(|m| match m.selected {
            Selection::List => false,
            Selection::Tile(Target::Entry(id)) => m.report.nodes[id].parent != Some(m.root),
            Selection::Tile(_) | Selection::Filtered => true,
        })
    }

    fn pick_tile(&mut self, target: Target, double: bool, cx: &mut Context<Self>) {
        if !self.ready() {
            return;
        }
        let Some(map) = self.map.as_mut() else { return };
        let row = map.list_row(target, &self.entries);
        if row.is_none() && target.id() != map.root {
            return;
        }
        cx.emit(PaneEvent::Activate);
        map.opening = None;
        map.selected = Selection::Tile(target);
        if let Some(ix) = row
            && self.selected != Some(Row::Entry(ix))
        {
            self.set_cursor(Row::Entry(ix), cx);
        } else {
            cx.emit(PaneEvent::Selection);
        }
        if double {
            self.open_selected_tile(cx);
        }
        cx.notify();
    }

    pub(super) fn open_selected_tile(&mut self, cx: &mut Context<Self>) {
        let Some(map) = self.map.as_mut() else { return };
        if let Selection::Tile(target) = map.selected {
            if let Target::Entry(id) = target {
                self.open_tile(id, true, cx);
            } else {
                map.zoom_in(target);
                cx.notify();
            }
        }
    }
}

impl SizeMap {
    fn new(entries: &[Entry], report: Arc<Report>, root: usize, options: PaneOptions) -> Self {
        let mut map = Self::snapshot(report, root);
        map.update(entries, options);
        map
    }

    fn snapshot(mut report: Arc<Report>, root: usize) -> Self {
        // A summary-only report can still show its total as undetailed bytes.
        if report.nodes.is_empty() {
            let mut summary = Report::default();
            summary.progress = report.progress;
            summary.nodes.push(Node {
                name: Default::default(),
                parent: None,
                kind: Kind::Folder,
                hidden: false,
                system: false,
                modified: None,
                bytes: report.progress.bytes,
                children: Vec::new(),
                complete: false,
            });
            report = Arc::new(summary);
        }
        let mut unknown = HashMap::new();
        if !report.nodes[root].complete {
            for (id, node) in report.nodes.iter().enumerate() {
                if !node.complete && node.kind == Kind::Folder {
                    let known: u64 = node.children.iter().map(|&id| report.nodes[id].bytes).sum();
                    if node.bytes > known {
                        unknown.insert(id, node.bytes - known);
                    }
                }
            }
        }
        Self {
            report,
            root,
            visible: Vec::new(),
            filtered: HashMap::new(),
            visibility: (true, true, true),
            unknown,
            zoom: Vec::new(),
            depth: 4,
            selected: Selection::List,
            opening: None,
        }
    }

    pub(super) fn clear_selection(&mut self) {
        self.zoom.clear();
        self.selected = Selection::List;
        self.opening = None;
    }

    pub(super) fn update(&mut self, entries: &[Entry], options: PaneOptions) {
        self.zoom.clear();
        self.opening = None;
        let live: HashMap<_, _> = entries
            .iter()
            .filter_map(|e| Some((e.path.file_name()?, e.kind)))
            .collect();
        let nodes = &self.report.nodes;
        // Cache only affected child lists. A name mask changes the root listing
        // alone, and excluded bytes stay in their own folder's grouped tail.
        let visibility = (options.show_hidden, options.show_system, options.show_dots);
        if self.visibility != visibility {
            self.visibility = visibility;
            self.filtered.clear();
            let shown = |n: &Node| {
                (options.show_hidden || !n.hidden)
                    && (options.show_system || !n.system)
                    && (options.show_dots
                        || !cfg!(windows)
                        || !n.name.as_encoded_bytes().starts_with(b"."))
            };
            for node in nodes.iter().filter(|n| n.bytes > 0 && !shown(n)) {
                if let Some(parent) = node.parent.filter(|&id| id != self.root) {
                    self.filtered.entry(parent).or_insert_with(|| {
                        nodes[parent]
                            .children
                            .iter()
                            .copied()
                            .filter(|&id| nodes[id].bytes > 0 && shown(&nodes[id]))
                            .collect()
                    });
                }
            }
        }
        self.visible.clear();
        self.visible
            .extend(nodes[self.root].children.iter().copied().filter(|&id| {
                let item = &nodes[id];
                item.bytes > 0
                    && item.kind != Kind::Other
                    && live.get(item.name.as_os_str()) == Some(&item.kind)
            }));
        if let Selection::Tile(target) = self.selected
            && (!matches!(target, Target::Entry(_)) || self.list_row(target, entries).is_none())
        {
            self.selected = Selection::Filtered;
        }
    }

    fn list_row(&self, target: Target, entries: &[Entry]) -> Option<usize> {
        let mut id = target.id();
        let mut node = self.report.nodes.get(id)?;
        while let Some(parent) = node.parent {
            if parent == self.root {
                return entries
                    .iter()
                    .position(|e| e.kind == node.kind && e.path.file_name() == Some(&node.name));
            }
            if self
                .filtered
                .get(&parent)
                .is_some_and(|children| !children.contains(&id))
            {
                return None;
            }
            id = parent;
            node = &self.report.nodes[parent];
        }
        None
    }

    fn zoom_in(&mut self, target: Target) {
        if let Some(region) = self.zoom_target(target) {
            self.zoom.push(region);
        }
    }

    fn selected_target(&self, pane: &FilePane) -> Option<Target> {
        match self.selected {
            Selection::Tile(target) => Some(target),
            Selection::Filtered => None,
            Selection::List => {
                let name = pane.current()?.path.file_name()?;
                self.visible
                    .iter()
                    .take(layout::ROOT_ITEMS)
                    .copied()
                    .find(|&id| self.report.nodes[id].name == name)
                    .map(Target::Entry)
            }
        }
    }

    fn tooltip(&self, tile: Tile, display: impl FnOnce(PathBuf) -> SharedString) -> String {
        let id = tile.target.id();
        if id >= self.report.nodes.len() {
            return String::new();
        }
        let mut path = self.report.path_below(self.root, id);
        match tile.target {
            Target::Others(_) => path.push(label("usage.map.other")),
            Target::Unknown(_) => path.push(label("usage.map.unknown")),
            Target::Entry(_) => {}
        }
        format!(
            "{}\n{} · {} {}% · {} {}%",
            display(path),
            map_size(tile.bytes),
            label("usage.map.parent"),
            self.share(tile),
            label("usage.map.total"),
            decimal(tile.bytes as f64 * 100. / self.report.nodes[self.root].bytes as f64),
        )
    }

    fn share(&self, tile: Tile) -> String {
        let parent = match tile.target {
            Target::Entry(id) => self.report.nodes[id].parent.unwrap_or(self.root),
            group => group.id(),
        };
        decimal(tile.bytes as f64 * 100. / self.report.nodes[parent].bytes as f64)
    }

    fn render_tiles<T: TileHost>(
        &self,
        selected: Option<Target>,
        exact: bool,
        width: f32,
        height: f32,
        cx: &Context<T>,
    ) -> Div {
        let theme = cx.theme();
        let colors = [
            theme.blue,
            theme.cyan,
            theme.green,
            theme.yellow,
            theme.magenta,
        ];
        let tiles = self.layout(width, height);
        let chart = div().relative().size_full().overflow_hidden();
        if tiles.is_empty() {
            return chart
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(label("usage.map.empty"));
        }
        chart.children(tiles.into_iter().enumerate().map(|(i, tile)| {
            let Tile {
                target,
                bytes,
                rect,
                expanded,
            } = tile;
            let selected = selected == Some(target);
            let (name, color) = match target {
                Target::Entry(id) => (
                    self.report.nodes[id].name.to_string_lossy().into_owned(),
                    colors[i % colors.len()],
                ),
                Target::Others(_) => (label("usage.map.other"), theme.muted_foreground),
                Target::Unknown(_) => (label("usage.map.unknown"), theme.muted_foreground),
            };
            let owner = cx.weak_entity();
            // Paint parents first. A child's hitbox masks only the covered part
            // of its parent, leaving the frame and heading independently clickable.
            div()
                .id(layout::key(target))
                .test_support()
                .role(Role::ListBoxOption)
                .aria_selected(selected)
                .aria_label(name.clone())
                .absolute()
                .left(rems(rect.x))
                .top(rems(rect.y))
                .w(rems(rect.width))
                .h(rems(rect.height))
                .overflow_hidden()
                .block_mouse_except_scroll()
                .when(rect.width > 0.2 && rect.height > 0.2, |d| d.border_1())
                .border_color(if selected {
                    theme.link
                } else {
                    theme.background
                })
                .bg(theme
                    .background
                    .blend(color.opacity(if selected { 0.41 } else { 0.23 })))
                .tooltip(move |win, cx| {
                    // Resolve a full path only for the tile under the pointer.
                    let text = owner
                        .read_with(cx, |host, _| host.tile_hint(tile))
                        .unwrap_or_default();
                    Tooltip::new(text).build(win, cx)
                })
                .map(|d| itinavis_ui_components::motion::hover_outline(d, Some(color), None))
                .on_click(cx.listener(move |host, event: &ClickEvent, win, cx| {
                    host.click_tile(target, event.click_count() == 2, win, cx);
                }))
                .when(rect.width > 2. && rect.height > 1.25, |d| {
                    d.child(
                        div()
                            .px_1()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .text_xs()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .when(!expanded && rect.height >= 2.65, |d| {
                                let share = self.share(tile);
                                d.child(div().truncate().child(if rect.width < 7. {
                                    format!("{share}%")
                                } else {
                                    format!("{} · {share}%", format_size(bytes, exact))
                                }))
                            }),
                    )
                })
        }))
    }

    fn search_button<T: TileHost>(cx: &Context<T>) -> Button {
        Button::new("map-search")
            .small()
            .ghost()
            .icon(assets::IconName::Search)
            .disabled(!crate::ActivityKind::Search.enabled())
            .tooltip(label("snapshot.search"))
            .accessibility_label(label("snapshot.search"))
            .on_click(cx.listener(|host, _, win, cx| search::snapshot_search(host, win, cx)))
    }

    fn depth_button<T: TileHost>(&self, cx: &Context<T>) -> impl IntoElement + use<T> {
        let depth = self.depth;
        let owner = cx.weak_entity();
        Button::new("map-depth")
            .small()
            .ghost()
            .icon(assets::IconName::Layers)
            .tooltip(label("usage.map.depth"))
            .accessibility_label(label("usage.map.depth"))
            .label(depth.to_string())
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.label(label("usage.map.depth"));
                for value in 1..=MAX_DEPTH {
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(value.to_string())
                            .checked(value == depth)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |host, cx| {
                                    if let Some(map) = host.map_mut() {
                                        map.depth = value;
                                        cx.notify();
                                    }
                                });
                            }),
                    );
                }
                menu
            })
    }

    fn toolbar(&self, pane: &FilePane, cx: &Context<FilePane>) -> Div {
        let selected = self.selected_target(pane);
        let region = self.viewport();
        let title = if region.start > 0 {
            label("usage.map.other")
        } else if region.folder == self.root {
            label("usage.map.title")
        } else {
            self.report.nodes[region.folder]
                .name
                .to_string_lossy()
                .into_owned()
        };
        let button = |id, icon, key| {
            Button::new(id)
                .small()
                .ghost()
                .icon(icon)
                .tooltip(label(key))
                .accessibility_label(label(key))
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .text_xs()
            .when(!self.zoom.is_empty(), |d| {
                d.child(
                    button("map-back", assets::IconName::ZoomOut, "usage.map.back").on_click(
                        cx.listener(|pane, _, _, cx| {
                            if let Some(map) = pane.map.as_mut() {
                                map.zoom.pop();
                                cx.notify();
                            }
                        }),
                    ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .truncate()
                    .child(format_size(region.bytes, pane.options.exact_bytes)),
            )
            .child(Self::search_button(cx))
            .child(
                button(
                    "map-reveal",
                    assets::IconName::FolderSearch,
                    "usage.map.reveal",
                )
                .loading(self.opening.is_some())
                .disabled(!pane.ready() || !matches!(selected, Some(Target::Entry(_))))
                .on_click(cx.listener(|pane, _, _, cx| {
                    if let Some(Target::Entry(id)) =
                        pane.map.as_ref().and_then(|map| map.selected_target(pane))
                    {
                        pane.open_tile(id, false, cx);
                    }
                })),
            )
            .child(
                button("map-zoom", assets::IconName::ZoomIn, "usage.map.zoom")
                    .disabled(selected.and_then(|t| self.zoom_target(t)).is_none())
                    .on_click(cx.listener(|pane, _, _, cx| {
                        if let Some(target) =
                            pane.map.as_ref().and_then(|map| map.selected_target(pane))
                            && let Some(map) = pane.map.as_mut()
                        {
                            map.zoom_in(target);
                            cx.notify();
                        }
                    })),
            )
            .child(self.depth_button(cx))
            .child(
                Button::new("dismiss-map")
                    .small()
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip("Esc")
                    .accessibility_label(label("common.dismiss"))
                    .on_click(cx.listener(|pane, _, _, cx| pane.toggle_map(cx))),
            )
    }

    pub(super) fn render(&self, pane: &FilePane, cx: &Context<FilePane>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .h(relative(0.42))
            .min_h_0()
            .overflow_hidden()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(self.toolbar(pane, cx))
            .child(
                div()
                    .id("map-tiles")
                    .role(Role::ListBox)
                    .aria_label(label("usage.map.title"))
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mx_2()
                    .mb_1()
                    .overflow_hidden()
                    .child(container_query(cx.processor(
                        |pane, size: Size<Pixels>, window, cx| {
                            let rem = window.rem_size();
                            pane.map.as_ref().map_or_else(div, |map| {
                                map.render_tiles(
                                    map.selected_target(pane),
                                    pane.options.exact_bytes,
                                    size.width / rem,
                                    size.height / rem,
                                    cx,
                                )
                            })
                        },
                    ))),
            )
            .into_any_element()
    }
}
