//! Pane groups own the order of tabs. A tab keeps its live entities when moved.
use super::*;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use itinavis_ui_components::DropdownMenu;

mod badge;
pub(crate) use badge::{TabBadge, TabState};
mod create;
mod file_drop;
mod labels;
mod lift;
mod menu;
pub(crate) use create::{Content, TabPopup};
mod persistence;
mod selection;
pub(crate) use persistence::{
    LayoutWriter, Resume, ResumeView, SavedLayout, StartupWindow, WindowPlacement, initial_bounds,
};
mod strip;
pub(crate) use strip::{DividerDrag, PreviewLayout};
#[cfg(test)]
mod tests;
mod windows;
pub(crate) use windows::WindowAreas;

pub(super) type TabId = usize;

/// A terminal uses Shift to start a forward cycle. Remember that meaning
/// when focus moves to a file tab while the user still holds Ctrl.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TabCycle {
    Files,
    Terminal,
}

pub(super) struct ClosedTab {
    path: PathBuf,
    view: FileTabView,
}

/// Keep the content format of the tab while inheriting widths, colors and
/// fonts from the receiving pane.
pub(crate) struct FileTabView {
    design: Option<itinavis_files_ui::FileDesign>,
    navigation: itinavis_files_ui::Navigation,
    layout: itinavis_files_ui::FileLayout,
    brief: bool,
}

impl FileTabView {
    pub(crate) fn capture(pane: &FilePane) -> Self {
        let fields = if pane.folder().source.is_remote() {
            &pane.columns().remote
        } else {
            &pane.columns().local
        };
        Self {
            design: pane.design_override(),
            navigation: pane.navigation(),
            layout: fields.layout,
            brief: fields.brief,
        }
    }

    pub(crate) fn apply(self, pane: &mut FilePane, cx: &mut Context<FilePane>) {
        let mut columns = pane.columns().clone();
        let fields = if pane.folder().source.is_remote() {
            &mut columns.remote
        } else {
            &mut columns.local
        };
        fields.layout = self.layout;
        fields.brief = self.brief;
        pane.set_columns(columns, cx);
        pane.set_navigation(self.navigation, cx);
        pane.set_design(self.design, cx);
    }
}

pub(super) struct Group {
    pub active: TabId,
    pub(super) tabs: Vec<TabId>,
    scroll: strip::TabScroll,
    pub(super) marked: std::collections::BTreeSet<TabId>,
    anchor: Option<TabId>,
    pane_press: Option<Point<Pixels>>,
    lifts: std::cell::RefCell<lift::Lifts>,
}

impl Group {
    pub fn new(id: TabId) -> Self {
        Self {
            active: id,
            tabs: vec![id],
            scroll: Default::default(),
            marked: Default::default(),
            anchor: None,
            pane_press: None,
            lifts: Default::default(),
        }
    }

    fn remove(&mut self, id: TabId) -> Option<TabId> {
        let ix = self.tabs.iter().position(|&t| t == id)?;
        self.marked.remove(&id);
        if self.anchor == Some(id) {
            self.anchor = None;
        }
        self.tabs.remove(ix);
        if self.tabs.is_empty() {
            return None;
        }
        if self.active == id {
            self.active = self.tabs[ix.min(self.tabs.len() - 1)];
        }
        Some(self.active)
    }

    fn mark(&mut self, id: TabId, modifiers: Modifiers) {
        let extend = modifiers.control || modifiers.platform;
        if modifiers.shift {
            let anchor = *self.anchor.get_or_insert(self.active);
            let index = |id| self.tabs.iter().position(|&t| t == id).unwrap();
            let (a, b) = (index(anchor), index(id));
            if !extend {
                self.marked.clear();
            }
            self.marked.extend(&self.tabs[a.min(b)..=a.max(b)]);
        } else {
            if self.marked.is_empty() {
                self.marked.insert(self.active);
            }
            if !self.marked.remove(&id) {
                self.marked.insert(id);
            }
            self.anchor = Some(id);
        }
    }

    fn moving(&self, id: TabId) -> Vec<TabId> {
        if !self.marked.contains(&id) {
            return vec![id];
        }
        self.tabs
            .iter()
            .copied()
            .filter(|t| self.marked.contains(t))
            .collect()
    }

    fn set_marks(&mut self, ids: &[TabId], anchor: TabId) {
        self.marked = ids.iter().copied().collect();
        self.anchor = (!ids.is_empty()).then_some(anchor);
    }

    // Both the preview and the drop use the slot in the original strip.
    // Count only non-moving tabs before it, even for disjoint selections.
    fn inserted(&self, moving: &[TabId], before: Option<TabId>) -> Vec<TabId> {
        let slot = before
            .and_then(|id| self.tabs.iter().position(|&t| t == id))
            .unwrap_or(self.tabs.len());
        let mut order = Vec::with_capacity(self.tabs.len() + moving.len());
        let keep = |id: &&TabId| !moving.contains(id);
        order.extend(self.tabs[..slot].iter().filter(keep).copied());
        order.extend_from_slice(moving);
        order.extend(self.tabs[slot..].iter().filter(keep).copied());
        order
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    Center,
    Left,
    Right,
    Above,
    Below,
}

impl Placement {
    fn edge(self) -> Option<(SplitAxis, bool)> {
        match self {
            Self::Center => None,
            Self::Left => Some((SplitAxis::Columns, true)),
            Self::Right => Some((SplitAxis::Columns, false)),
            Self::Above => Some((SplitAxis::Rows, true)),
            Self::Below => Some((SplitAxis::Rows, false)),
        }
    }
}

impl Workspace {
    pub(super) fn group(&self, id: TabId) -> PaneId {
        self.groups
            .iter()
            .find(|(_, group)| group.tabs.contains(&id))
            .map(|(&id, _)| id)
            .expect("a tab always has a pane group")
    }

    pub(super) fn display_name(&self, id: TabId, cx: &App) -> String {
        let slot = &self.files[&id];
        if let Some(attempt) = &slot.attempt {
            return attempt.read(cx).title();
        }
        if slot.session.is_some() {
            return slot.connected_caption(cx);
        }
        if let Some(restore) = &slot.resume {
            return labels::resume_name(restore, slot.title.as_deref());
        }
        if let Some(title) = &slot.title {
            return title.clone();
        }
        if let Some(title) = slot.pane.read(cx).activity_caption(cx) {
            return title;
        }
        if slot.terminal_tab
            && let Some(shell) = &slot.shell
        {
            let shell = shell.read(cx);
            let count = self
                .files
                .range(..id)
                .filter(|(_, slot)| {
                    slot.terminal_tab
                        && slot.title.is_none()
                        && slot
                            .shell
                            .as_ref()
                            .is_some_and(|s| s.read(cx).title == shell.title)
                })
                .count();
            let mut title = shell.title.clone();
            if count != 0 {
                title.push_str(&format!(" ({count})"));
            }
            if !shell.running() {
                title.push_str(&format!(" · {}", label("terminal.disconnected")));
            }
            return title;
        }
        let folder = slot.pane.read(cx).displayed_folder();
        let path = &folder.path;
        path.file_name()
            .or_else(|| folder.source.archive_file()?.path.file_name())
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }

    pub(super) fn copy_session(&mut self, from: TabId, to: TabId, cx: &mut Context<Self>) {
        let resume = self.files[&from].resume.clone();
        let original = self.files[&from].pane.clone();
        let session = self.files[&from].session.clone();
        let bookmarks = self.files[&from].bookmarks.clone();
        let slot = self.files.get_mut(&to).unwrap();
        slot.pane
            .update(cx, |p, cx| p.inherit_sizes(original.read(cx)));
        if let Some(session) = &session {
            let title = session.title.clone();
            slot.pane.update(cx, |p, cx| p.set_server_name(title, cx));
        }
        slot.resume = resume;
        slot.session = session;
        slot.bookmarks = bookmarks;
        self.number_connection_tab(to);
    }

    pub(crate) fn select_tab(&mut self, id: TabId, win: &mut Window, cx: &mut Context<Self>) {
        if !self.files.contains_key(&id) {
            return;
        }
        // Alt+digit can replace the popup's anchor without a mouse press.
        let group = self.group(id);
        let tabs = self.groups.get_mut(&group).unwrap();
        tabs.scroll.reveal_active();
        self.tab_popup = None;
        self.dismiss_preview();
        self.expanded = false;
        self.activate(id, cx);
        self.focus_active_tab(win, cx);
        cx.notify();
    }

    fn focus_active_tab(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let id = self.active;
        if self.files[&id].pane.read(cx).is_activity() {
            self.files[&id]
                .pane
                .update(cx, |p, cx| p.focus_activity(win, cx));
        } else if self.files[&id].terminal_tab {
            self.focus_command(win, cx);
        } else {
            win.focus(&self.focus, cx);
        }
    }

    pub(super) fn create_tab(
        &mut self,
        from: TabId,
        folder: Option<Location>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if folder.is_none() && self.files[&from].pane.read(cx).is_activity() {
            // Activities have no file listing to duplicate.
            self.select_tab(from, win, cx);
            return;
        }
        if folder.is_none() && self.files[&from].terminal_tab {
            self.open_terminal(from, win, cx);
            return;
        }
        self.dismiss_preview();
        let group = self.group(from);
        let id = self.next_id;
        self.next_id += 1;
        let tabs = &mut self.groups.get_mut(&group).unwrap().tabs;
        let ix = tabs.iter().position(|t| *t == from).unwrap();
        tabs.insert(ix + 1, id);
        let duplicate = folder.is_none();
        let location = folder.unwrap_or_else(|| self.files[&from].pane.read(cx).folder().clone());
        self.add_files(id, location, win, cx);
        if duplicate {
            self.copy_session(from, id, cx);
            let source = self.files[&from].pane.read(cx);
            let mode = source.navigation();
            let design = source.design_override();
            let columns = source.columns().clone();
            let filter = source.filter().to_owned();
            let filter_mode = source.filter_mode();
            self.files[&id].pane.update(cx, |p, cx| {
                p.set_navigation(mode, cx);
                p.set_design(design, cx);
                p.set_columns(columns, cx);
                if !filter.is_empty() {
                    p.set_filter_with_mode(&filter, filter_mode, cx);
                }
            });
        }
        self.select_tab(id, win, cx);
    }

    pub(super) fn cycle_tab(&mut self, delta: isize, win: &mut Window, cx: &mut Context<Self>) {
        let group = &self.groups[&self.group(self.active)];
        let ix = group.tabs.iter().position(|&t| t == self.active).unwrap();
        let next = (ix as isize + delta).rem_euclid(group.tabs.len() as isize) as usize;
        self.select_single_tab(group.tabs[next], win, cx);
    }

    pub(crate) fn terminal_tab_key(
        &mut self,
        key: &Keystroke,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let m = key.modifiers;
        if m.shift && !m.control && !m.platform {
            self.next_pane(win, cx);
        } else if cx.platform_info().is_mac() && m.control != m.platform {
            self.cycle_tab(if m.shift { -1 } else { 1 }, win, cx);
        } else if m.control && !m.platform && (m.shift || self.ctrl_tab_cycle.is_some()) {
            self.ctrl_tab_cycle.get_or_insert(TabCycle::Terminal);
            self.cycle_tabs_with_modifiers(m.shift, win, cx);
        } else {
            // A plain Tab or an initial Ctrl+Tab still belongs to the PTY.
            return false;
        }
        true
    }

    pub(super) fn cycle_tabs_with_modifiers(
        &mut self,
        shift: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reverse = if cx.platform_info().is_mac() {
            shift
        } else {
            *self.ctrl_tab_cycle.get_or_insert(TabCycle::Files) == TabCycle::Files && shift
        };
        self.cycle_tab(if reverse { -1 } else { 1 }, win, cx);
    }

    pub(super) fn next_pane(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.expanded = false;
        if self.solo {
            self.dismiss_preview();
        }
        let groups: Vec<_> = self
            .layout
            .panes()
            .into_iter()
            .filter(|id| self.preview.as_ref().is_none_or(|v| !v.covers(*id)))
            .collect();
        if let Some(ix) = groups.iter().position(|&g| g == self.group(self.active)) {
            let dest = groups[(ix + 1) % groups.len()];
            self.activate(self.groups[&dest].active, cx);
            self.focus_active_tab(win, cx);
        }
        cx.notify();
    }

    pub(super) fn open_drives(
        &mut self,
        side: Option<usize>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_preview();
        if !self.solo
            && let Some(group) = side.and_then(|n| self.layout.panes().get(n).copied())
        {
            self.activate(self.groups[&group].active, cx);
        }
        win.focus(&self.focus, cx);
        self.update_pane(cx, |p, cx| p.drive_menu(win, cx));
    }

    pub(super) fn reopen_tab(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.closed.pop_front() else {
            return;
        };
        let folder = self.local.at(tab.path);
        if self.files.is_empty() {
            self.first_tab(folder, win, cx);
        } else {
            self.create_tab(self.active, Some(folder), win, cx);
        }
        self.update_pane(cx, |p, cx| tab.view.apply(p, cx));
    }

    fn forget_tab(&mut self, id: TabId, cx: &App) {
        if let Some(slot) = self.files.remove(&id) {
            let pane = slot.pane.read(cx);
            let folder = pane.folder();
            if !folder.source.is_remote() && !pane.is_activity() {
                self.closed.push_front(ClosedTab {
                    path: folder.path.clone(),
                    view: FileTabView::capture(pane),
                });
                self.closed.truncate(20);
            }
        }
    }

    pub(crate) fn closing_details(&self, ids: &[TabId], cx: &App) -> String {
        let mut lines = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for &id in ids {
            let slot = &self.files[&id];
            let folder = slot.pane.read(cx).folder();
            let Some(live) = &slot.session else {
                lines.push(if slot.shell.is_some() {
                    self.display_name(id, cx)
                } else {
                    self.describe(folder, cx)
                });
                continue;
            };
            if !seen.insert(Arc::as_ptr(live)) {
                continue;
            }
            lines.push(live.title.clone());
            let mut elevated = Vec::new();
            for (&tab, other) in self.files.iter().filter(|(_, slot)| slot.belongs_to(live)) {
                let state = label(if ids.contains(&tab) {
                    "tabs.close"
                } else {
                    "server.layout.stays_open"
                });
                let kind = if other.terminal_tab {
                    label("server.layout.terminal")
                } else if other.is_elevated(cx) {
                    let folder = other.pane.read(cx).folder();
                    if !elevated
                        .iter()
                        .any(|source| Arc::ptr_eq(source, &folder.source))
                    {
                        elevated.push(folder.source.clone());
                    }
                    self.describe(folder, cx)
                } else {
                    other
                        .pane
                        .read(cx)
                        .folder()
                        .path
                        .to_string_lossy()
                        .replace('\\', "/")
                };
                lines.push(format!(
                    "  {state} · {} · {kind}",
                    self.display_name(tab, cx)
                ));
            }
            for source in live
                .files
                .get()
                .map(|location| &location.source)
                .into_iter()
                .chain(&elevated)
            {
                let transfers = self.transfers.active_for(source);
                if !transfers.is_empty() {
                    lines.push(label("transfer.continues"));
                    lines.extend(transfers);
                }
            }
        }
        lines.join("\n")
    }

    pub(super) fn close_tab_selection(
        &mut self,
        id: TabId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.files.contains_key(&id) {
            return;
        }
        let group = self.group(id);
        let tabs = &self.groups[&group];
        if tabs.marked.len() > 1 && tabs.marked.contains(&id) {
            Self::cancel_tab_capture(win, cx);
            let mut ids = tabs.moving(id);
            ids.retain(|&t| self.can_close_selected(t, cx));
            self.confirm_close_tabs(group, &ids, "tabs.close_selected", win, cx);
            return;
        }
        self.close_tab(id, win, cx);
    }

    // Internal cleanup (for example cancelling one login) always targets one tab.
    pub(super) fn close_tab(&mut self, id: TabId, win: &mut Window, cx: &mut Context<Self>) {
        Self::cancel_tab_capture(win, cx);
        if self.locked(id, cx) {
            self.notice = Some(label("terminal.lock.locked"));
            cx.notify();
            return;
        }
        if self
            .files
            .get(&id)
            .is_none_or(|s| s.pinned || s.pane.read(cx).renaming(cx))
        {
            return;
        }
        let group = self.group(id);
        if self.groups[&group].tabs.len() == 1 {
            // Opening a confirmation on another pane must not switch drafts
            // or reset the command recipients before the layout changes.
            self.request_close_group(group, win, cx);
            return;
        }
        let closes_session = self.files[&id].terminal_tab
            || self.files[&id].session.as_ref().is_some_and(|live| {
                self.files.values().filter(|s| s.belongs_to(live)).count() == 1
            })
            || self.files[&id].shell.as_ref().is_some_and(|shell| {
                self.files
                    .values()
                    .filter(|s| s.shell.as_ref() == Some(shell))
                    .count()
                    == 1
            });
        if closes_session && self.settings.confirm_close_tab {
            self.confirm_close_tab(group, id, win, cx);
        } else {
            self.remove_tab(group, id, win, cx);
        }
    }

    fn confirm_close_tab(
        &self,
        group: PaneId,
        id: TabId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let pane = self.files[&id].pane.entity_id();
        let text = self.closing_details(&[id], cx);
        let dont_ask = cx.new(|_| false);
        win.open_alert_dialog(cx, move |dialog, _, cx| {
            let owner = owner.clone();
            let dont_ask = dont_ask.clone();
            dialog
                .confirm()
                .title(label("tabs.close"))
                .description(text.clone())
                .child(commands::dont_ask_again(&dont_ask, cx))
                .footer(commands::buttons("tabs.close"))
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        let Some(tabs) = w.groups.get(&group) else {
                            return;
                        };
                        if !tabs.tabs.contains(&id)
                            || w.files[&id].pane.entity_id() != pane
                            || !w.can_close_selected(id, cx)
                        {
                            return;
                        }
                        if tabs.tabs.len() == 1 {
                            w.close_group(group, win, cx);
                        } else {
                            w.remove_tab(group, id, win, cx);
                        }
                        if *dont_ask.read(cx) {
                            w.settings.confirm_close_tab = false;
                            w.save_settings(cx);
                        }
                    });
                    true
                })
        });
    }

    fn close_siblings(
        &mut self,
        keep: TabId,
        right: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group = self.group(keep);
        let tabs = &self.groups[&group].tabs;
        let kept = self.groups[&group].moving(keep);
        let start = if right {
            tabs.iter().rposition(|id| kept.contains(id)).unwrap() + 1
        } else {
            0
        };
        let ids = tabs[start..]
            .iter()
            .copied()
            .filter(|&id| !kept.contains(&id) && self.can_close_selected(id, cx))
            .collect::<Vec<_>>();
        let title = if right {
            "tabs.close_right"
        } else {
            "tabs.close_others"
        };
        self.confirm_close_tabs(group, &ids, title, win, cx);
    }

    fn confirm_close_tabs(
        &mut self,
        group: PaneId,
        ids: &[TabId],
        title: &'static str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() {
            return;
        }
        let anchors = ids
            .iter()
            .map(|&id| (id, self.files[&id].pane.entity_id()))
            .collect::<Vec<_>>();
        let body = self.closing_details(ids, cx);
        let whole_group = self.groups[&group].tabs.len() == ids.len();
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |d, _, _| {
            let owner = owner.clone();
            let anchors = anchors.clone();
            d.confirm()
                .title(label(title))
                .description(body.clone())
                .footer(commands::buttons("pane.close"))
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        let Some(tabs) = w.groups.get(&group) else {
                            return;
                        };
                        if anchors.iter().any(|&(id, pane)| {
                            !tabs.tabs.contains(&id)
                                || w.locked(id, cx)
                                || w.files[&id].pinned
                                || w.files[&id].pane.read(cx).renaming(cx)
                                || w.files[&id].pane.entity_id() != pane
                        }) {
                            return;
                        }
                        if anchors.len() == tabs.tabs.len() {
                            if whole_group {
                                w.close_group(group, win, cx);
                            }
                            return;
                        }
                        for &(id, _) in &anchors {
                            w.remove_tab(group, id, win, cx);
                        }
                    });
                    true
                })
        });
    }

    fn remove_tab(&mut self, group: PaneId, id: TabId, win: &mut Window, cx: &mut Context<Self>) {
        if self.locked(id, cx) {
            return;
        }
        self.dismiss_preview();
        let next = self.groups.get_mut(&group).unwrap().remove(id).unwrap();
        self.forget_tab(id, cx);
        if id == self.active {
            self.select_tab(next, win, cx);
        }
        cx.notify();
    }

    pub(super) fn close_active(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.request_close_group(self.group(self.active), win, cx);
    }

    fn request_close_group(&mut self, group: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        Self::cancel_tab_capture(win, cx);
        self.dismiss_preview();
        self.expanded = false;
        let tabs = &self.groups[&group].tabs;
        if tabs
            .iter()
            .any(|id| self.files[id].pane.read(cx).renaming(cx))
        {
            self.notice = Some(label("status.working"));
            cx.notify();
            return;
        }
        if tabs.iter().any(|id| self.locked(*id, cx)) {
            self.notice = Some(label("terminal.lock.locked"));
            cx.notify();
            return;
        }
        if tabs.iter().any(|id| self.files[id].pinned) {
            self.notice = Some(label("pane.unpin_first"));
            cx.notify();
            return;
        }
        if tabs.len() > 1 {
            let owner = cx.weak_entity();
            let ids = tabs.clone();
            let names = self.closing_details(&ids, cx);
            win.open_alert_dialog(cx, move |dialog, _, _| {
                let owner = owner.clone();
                let ids = ids.clone();
                dialog
                    .confirm()
                    .title(label("pane.close"))
                    .description(names.clone())
                    .footer(commands::buttons("pane.close"))
                    .on_ok(move |_, win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            if w.groups.get(&group).is_some_and(|g| g.tabs == ids)
                                && ids.iter().all(|&id| w.can_close_selected(id, cx))
                            {
                                w.close_group(group, win, cx);
                            }
                        });
                        true
                    })
            });
        } else if self.settings.confirm_close_tab
            && (self.files[&tabs[0]].session.is_some() || self.files[&tabs[0]].shell.is_some())
        {
            self.confirm_close_tab(group, tabs[0], win, cx);
        } else {
            self.close_group(group, win, cx);
        }
    }

    fn close_group(&mut self, group: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        if self.groups[&group]
            .tabs
            .iter()
            .any(|id| self.locked(*id, cx))
        {
            return;
        }
        let old = self.groups.remove(&group).unwrap();
        if let Some(next) = self.layout.neighbor(group) {
            self.layout.close(group);
            for tab in old.tabs {
                self.forget_tab(tab, cx);
            }
            self.select_tab(self.groups[&next].active, win, cx);
        } else {
            for tab in old.tabs {
                self.forget_tab(tab, cx);
            }
            self.reset_empty_window(win, cx);
        }
        self.layout_epoch += 1;
        cx.notify();
    }

    fn dock_group(
        &mut self,
        source: PaneId,
        target: PaneId,
        placement: Placement,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_preview();
        if self.layout.dock(source, target, placement.edge()) {
            if placement == Placement::Center {
                // A splitter is keyed by its right or lower subtree's first group.
                let a = self.ratios.remove(&source);
                let b = self.ratios.remove(&target);
                if let Some(r) = a {
                    self.ratios.insert(target, r);
                }
                if let Some(r) = b {
                    self.ratios.insert(source, r);
                }
            }
            self.solo = false;
            self.layout_epoch += 1;
            self.activate(self.groups[&source].active, cx);
            cx.notify();
        }
    }

    pub(super) fn swap_panes(&mut self, cx: &mut Context<Self>) {
        self.dismiss_preview();
        let source = self.group(self.active);
        if let Some(target) = self.layout.neighbor(source) {
            self.dock_group(source, target, Placement::Center, cx);
        }
    }

    pub(crate) fn separate_terminal(
        &mut self,
        terminal: PaneId,
        files: PaneId,
        axis: SplitAxis,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placement = match axis {
            SplitAxis::Rows => Placement::Below,
            SplitAxis::Columns => Placement::Right,
        };
        let landing = windows::Landing {
            group: self.group(files),
            before: None,
            placement,
        };
        self.move_tabs(terminal, vec![terminal], landing, win, cx);
    }

    fn move_tab(
        &mut self,
        id: TabId,
        target: PaneId,
        before: Option<TabId>,
        placement: Placement,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.files.contains_key(&id) || !self.groups.contains_key(&target) {
            return;
        }
        let moving = self.groups[&self.group(id)].moving(id);
        let landing = windows::Landing {
            group: target,
            before,
            placement,
        };
        self.move_tabs(id, moving, landing, win, cx);
    }

    fn move_tabs(
        &mut self,
        id: TabId,
        moving: Vec<TabId>,
        landing: windows::Landing,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let windows::Landing {
            group: target,
            before,
            placement,
        } = landing;
        self.dismiss_preview();
        let source = self.group(id);
        let edge = placement.edge();
        let marked = self.groups[&source].marked.contains(&id);
        if before == Some(id) && moving.len() == 1 {
            return;
        }
        let entire = self.groups[&source].tabs.len() == moving.len();
        if entire && (source == target || edge.is_some()) {
            if source != target {
                self.dock_group(source, target, placement, cx);
            }
            return;
        }
        let dest = if let Some((axis, before)) = edge {
            let new = self.next_id;
            self.next_id += 1;
            self.layout.split(target, new, axis);
            if before {
                self.layout.dock(new, target, None);
            }
            let mut group = Group::new(id);
            group.tabs.clone_from(&moving);
            self.groups.insert(new, group);
            self.solo = false;
            new
        } else {
            target
        };
        let order = edge
            .is_none()
            .then(|| self.groups[&dest].inserted(&moving, before));
        if source != dest {
            let original = self.groups.get_mut(&source).unwrap();
            for &tab in &moving {
                original.remove(tab);
            }
        }
        if entire {
            self.groups.remove(&source);
            self.layout.close(source);
        }
        if let Some(order) = order {
            self.groups.get_mut(&dest).unwrap().tabs = order;
        }
        if marked {
            self.groups.get_mut(&dest).unwrap().set_marks(&moving, id);
        }
        if dest != source {
            for tab in moving {
                self.refresh_tab_columns(tab, cx);
            }
        }
        self.select_tab(id, win, cx);
        if edge.is_some() || entire {
            self.layout_epoch += 1;
        }
        cx.notify();
    }

    pub(super) fn reset_layout(&mut self, cx: &mut Context<Self>) {
        self.dismiss_preview();
        self.solo = false;
        self.ratios.clear();
        let mut groups = self.groups.keys().copied();
        let mut last = groups.next().unwrap();
        self.layout = Layout::Pane(last);
        for id in groups {
            self.layout.split(last, id, SplitAxis::Columns);
            last = id;
        }
        self.layout_epoch += 1;
        cx.notify();
    }
}
