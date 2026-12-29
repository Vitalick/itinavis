use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod named;
#[cfg(test)]
mod tests;
mod windows;
pub(crate) use named::Resume;
pub(crate) use windows::{LayoutWriter, StartupWindow, WindowPlacement, initial_bounds};

/// An offline placeholder has no listing or running shell. Keep those
/// properties separately until the user explicitly reopens the provider.
#[derive(Default)]
pub(crate) struct ResumeView {
    filter: String,
    filter_mode: itinavis_files_ui::FilterMode,
    position: itinavis_files_ui::PanePosition,
    pub(crate) linked_files: Option<EntityId>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedLayout {
    version: u8,
    startup: view::Environment,
    layout: Layout,
    active: PaneId,
    groups: BTreeMap<PaneId, SavedGroup>,
    ratios: BTreeMap<PaneId, f32>,
    #[serde(default)]
    servers_pinned: bool,
    #[serde(default)]
    server_view: remote::ServerView,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pinned_plugin_sections: BTreeMap<String, bool>,
    #[serde(default)]
    placement: Option<WindowPlacement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    others: Vec<SavedLayout>,
}

#[derive(Clone, Serialize, Deserialize)]
struct SavedGroup {
    selected: usize,
    tabs: Vec<SavedTab>,
}

#[derive(Clone, Serialize, Deserialize)]
struct SavedTab {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resume: Option<Resume>,
    path: Option<PathBuf>,
    title: Option<String>,
    pinned: bool,
    locked: bool,
    navigation: itinavis_files_ui::Navigation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    design: Option<itinavis_files_ui::FileDesign>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    filter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    filter_mode: Option<itinavis_files_ui::FilterMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    columns: Option<itinavis_files_ui::ColumnSet>,
    #[serde(default)]
    position: itinavis_files_ui::PanePosition,
    #[serde(default)]
    linked_files: Option<(PaneId, usize)>,
}

impl SavedTab {
    fn local(navigation: itinavis_files_ui::Navigation) -> Self {
        Self {
            resume: None,
            path: None,
            title: None,
            pinned: false,
            locked: false,
            navigation,
            design: None,
            filter: String::new(),
            filter_mode: None,
            columns: None,
            position: Default::default(),
            linked_files: None,
        }
    }
}

impl SavedLayout {
    /// Blank windows are live drop targets. Only keep one when the entire
    /// desktop is empty. Promote a populated window with its own placement
    /// before creating any native window, including for older profiles.
    fn with_desktop_windows(mut self, windows: impl Iterator<Item = Self>) -> Self {
        let mut populated = windows.filter(|window| !window.groups.is_empty());
        if self.groups.is_empty()
            && let Some(mut first) = populated.next()
        {
            first.startup = self.startup;
            self = first;
        }
        self.others = populated.take(63).collect();
        self
    }

    fn valid(&self) -> bool {
        // An empty window has no tab groups. An empty group inside a split
        // still indicates a broken snapshot and must trigger backup recovery.
        if self.groups.is_empty() {
            return self.active == 0 && self.layout == Layout::Pane(0) && self.ratios.is_empty();
        }
        let ids = self.layout.panes();
        let unique = ids.iter().copied().collect::<BTreeSet<_>>();
        self.groups.len() <= 256
            && self.groups.values().all(|g| g.tabs.len() <= 512)
            && ids.len() == unique.len()
            && ids.len() == self.groups.len()
            && unique.contains(&self.active)
            && ids.iter().all(|id| {
                *id < usize::MAX / 2
                    && self
                        .groups
                        .get(id)
                        .is_some_and(|group| group.selected < group.tabs.len())
            })
            && self.ratios.values().all(|v| (0.01..=0.99).contains(v))
    }

    pub(crate) fn restart_bounds(&self, cx: &App) -> Option<(WindowBounds, Option<DisplayId>)> {
        self.placement
            .as_ref()?
            .bounds(cx)
            .map(|(bounds, id)| (bounds, Some(id)))
    }

    pub(crate) fn restart_folder(&self) -> Option<&std::path::Path> {
        if self.version != 1
            || !self.valid()
            || self.others.len() > 63
            || self
                .others
                .iter()
                .any(|w| !w.valid() || w.version != 1 || !w.others.is_empty())
        {
            return None;
        }
        let group = self.groups.get(&self.active)?;
        let tab = group.tabs.get(group.selected)?;
        tab.path
            .as_deref()
            .filter(|p| tab.resume.is_none() && restorable(p))
    }

    fn use_launch_folder(&mut self) {
        if let Some(group) = self.groups.get_mut(&self.active) {
            let tab = &group.tabs[group.selected];
            let local = SavedTab {
                design: tab.design,
                ..SavedTab::local(tab.navigation)
            };
            if tab.resume.is_some() && group.tabs.len() < 512 {
                // Explicit paths should not overwrite a disconnected session.
                group.selected = group.tabs.len();
                group.tabs.push(local);
            } else {
                group.tabs[group.selected] = local;
            }
        } else {
            self.groups.insert(
                self.active,
                SavedGroup {
                    selected: 0,
                    tabs: vec![SavedTab::local(self.startup.navigation)],
                },
            );
        }
    }
}

impl Workspace {
    fn snapshot(&self, cx: &App) -> SavedLayout {
        self.capture_layout(false, cx)
    }
    fn capture_layout(&self, named: bool, cx: &App) -> SavedLayout {
        let mut layout = self.layout.clone();
        let mut references = std::collections::HashMap::new();
        let mut links = Vec::new();
        let mut groups: BTreeMap<_, _> = self
            .groups
            .iter()
            .filter_map(|(&id, group)| {
                let origin = self.files[&group.active].pane.read(cx).activity_origin(cx);
                let mut selected = 0;
                let mut tabs = Vec::new();
                let mut activity_only = true;
                let defaults = self.settings.columns_for(id);
                for &tab in &group.tabs {
                    let slot = &self.files[&tab];
                    let pane = slot.pane.read(cx);
                    if pane.is_activity() {
                        continue;
                    }
                    activity_only = false;
                    let folder = pane.folder().host_folder();
                    let mut resume = Resume::capture(slot, cx);
                    if !named {
                        // A retry overlays the previous session until login succeeds.
                        // Keep its saved profile, never the transient login form.
                        if slot.attempt.is_some() && slot.resume.is_none() && slot.session.is_none()
                        {
                            continue;
                        }
                        match &mut resume {
                            Some(Resume::Server { profile: None, .. } | Resume::Hidden) => continue,
                            Some(Resume::Stream {
                                protocol,
                                device,
                                missing,
                            }) => {
                                // Keep only an existing offline placeholder. Live streams,
                                // custom names and device paths are private to the session.
                                if slot.resume.is_none()
                                    || Shell::stream_provider(protocol).is_none()
                                {
                                    continue;
                                }
                                *device = None;
                                *missing = false;
                            }
                            _ => {}
                        }
                    }
                    if resume.is_none() && (folder.source.is_remote() || !restorable(&folder.path))
                    {
                        continue;
                    }
                    if tab == group.active || origin == Some(slot.pane.entity_id()) {
                        selected = tabs.len();
                    }
                    let pending = slot.resume.as_ref().and(slot.resume_view.as_deref());
                    let addon_files = matches!(resume, Some(Resume::AddonFiles { .. }));
                    if resume.is_none() {
                        references.insert(slot.pane.entity_id(), (id, tabs.len()));
                    } else if let Some(target) = slot
                        .shell
                        .as_ref()
                        .and_then(|shell| shell.read(cx).linked_files)
                        .or_else(|| pending.and_then(|view| view.linked_files))
                    {
                        links.push((id, tabs.len(), target));
                    }
                    let columns = match &resume {
                        None => (pane.columns().local != defaults.local)
                            .then(|| pane.columns().local.clone()),
                        Some(Resume::Server { files: true, .. } | Resume::AddonFiles { .. }) => {
                            (pane.columns().remote != defaults.remote)
                                .then(|| pane.columns().remote.clone())
                        }
                        _ => None,
                    };
                    tabs.push(SavedTab {
                        path: resume.is_none().then(|| folder.path.clone()),
                        position: if resume.is_none() || addon_files {
                            pending
                                .map_or_else(|| pane.host_position(), |view| view.position.clone())
                        } else {
                            Default::default()
                        },
                        linked_files: None,
                        title: slot.title.clone().filter(|_| {
                            !matches!(resume, Some(Resume::Hidden))
                                && (named || !matches!(resume, Some(Resume::Stream { .. })))
                        }),
                        pinned: slot.pinned,
                        locked: pane.path_locked(),
                        navigation: pane.navigation(),
                        design: pane.design_override(),
                        filter: if resume.is_none() || addon_files {
                            pending.map_or_else(
                                || pane.filter().to_owned(),
                                |view| view.filter.clone(),
                            )
                        } else {
                            String::new()
                        },
                        filter_mode: (resume.is_none() || addon_files).then(|| {
                            pending.map_or_else(|| pane.filter_mode(), |view| view.filter_mode)
                        }),
                        resume,
                        columns,
                    });
                }
                if activity_only {
                    // Search terms and results are session-local. A detached
                    // search must not restore as a second empty folder window.
                    layout.close(id);
                    return None;
                }
                if tabs.is_empty() {
                    tabs.push(SavedTab::local(self.settings.startup.navigation));
                }
                Some((id, SavedGroup { selected, tabs }))
            })
            .collect();
        for (group, index, target) in links {
            groups.get_mut(&group).unwrap().tabs[index].linked_files =
                references.get(&target).copied();
        }
        let mut ratios = self.ratios.clone();
        let active = if groups.is_empty() {
            layout = Layout::Pane(0);
            ratios.clear();
            0
        } else {
            let current = self.group(self.active);
            if groups.contains_key(&current) {
                current
            } else {
                layout.panes()[0]
            }
        };
        SavedLayout {
            version: 1,
            startup: self.settings.startup,
            layout,
            active,
            groups,
            ratios,
            servers_pinned: self.server_view.visible && self.server_view.pinned,
            pinned_plugin_sections: self.pinned_plugin_sections(),
            server_view: {
                let mut state = self.server_view;
                state.visible &= state.pinned;
                state.commands_visible &= state.commands_pinned;
                state
            },
            placement: self.placement.clone(),
            others: Vec::new(),
        }
    }

    /// Keep the window that requested UAC in front, even if it is secondary.
    /// This snapshot crosses the process boundary once and is never a preset.
    pub(crate) fn restart_snapshot(
        &self,
        folder: &std::path::Path,
        cx: &Context<Self>,
    ) -> Option<SavedLayout> {
        let others = Self::other_workspaces(cx);
        if others.len() > 63 || !restorable(folder) {
            return None;
        }
        let mut saved = self.capture_layout(true, cx);
        if saved.active != self.group(self.active) {
            return None;
        }
        let group = saved.groups.get_mut(&saved.active)?;
        let tab = group.tabs.get_mut(group.selected)?;
        if tab.resume.is_some() {
            return None;
        }
        if tab.path.as_deref() != Some(folder) {
            tab.position = Default::default();
            tab.path = Some(folder.to_owned());
            tab.filter.clear();
        }
        let result =
            saved.with_desktop_windows(others.iter().map(|w| w.read(cx).capture_layout(true, cx)));
        result.restart_folder()?;
        Some(result)
    }

    // A native window can close before the last reference to its workspace
    // goes away. It must not be captured again or receive the desktop writer.
    fn other_layout_windows(cx: &Context<Self>) -> std::vec::IntoIter<Entity<Self>> {
        let mut windows = Self::other_workspaces(cx);
        windows.retain(|window| !window.read(cx).layout_finished);
        windows.into_iter()
    }

    // Closing windows in sequence preserves the desktop. Closing tabs in a
    // remaining window starts a new snapshot of just the open windows.
    pub(super) fn discard_closed_windows(&mut self, cx: &mut Context<Self>) {
        if self.secondary_window {
            let primary = Self::other_layout_windows(cx).find(|w| !w.read(cx).secondary_window);
            if let Some(primary) = primary {
                primary.update(cx, |w, _| w.closed_windows.clear());
            }
        } else {
            self.closed_windows.clear();
        }
    }

    fn desktop_snapshot(&self, cx: &Context<Self>) -> SavedLayout {
        let mut saved = self.closed_windows.clone();
        saved.push(self.snapshot(cx));
        let primary = saved.remove(0);
        let others = Self::other_layout_windows(cx)
            .filter(|w| w.read(cx).secondary_window)
            .map(|w| w.read(cx).snapshot(cx));
        primary.with_desktop_windows(saved.into_iter().chain(others))
    }

    // Capture on move/resize even when tab restoration is disabled. Like
    // the desktop writer, a final close supersedes any queued disk write.
    pub(crate) fn schedule_placement_save(&mut self, cx: &mut Context<Self>) {
        if self.layout_finished || self.secondary_window || !self.closed_windows.is_empty() {
            return;
        }
        let wait = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(300));
        self.pending_placement = Some(cx.spawn(async move |owner, cx| {
            wait.await;
            let Ok(Some((writer, placement))) = owner.update(cx, |w, _| {
                let placement = w.placement.clone()?;
                Some((w.layout_writer.advance(), placement))
            }) else {
                return;
            };
            let path = settings::config_file("window.json");
            if let Err(error) = cx
                .background_spawn(async move { writer.write_placement(path?, &placement) })
                .await
            {
                let _ = owner.update(cx, |w, cx| {
                    w.settings_error = Some(error.to_string());
                    cx.notify();
                });
            }
        }));
    }

    /// Keep a single writer after the first window closes. Retain its panes
    /// when the user then closes the rest of the desktop.
    pub(crate) fn finish_layout(&mut self, cx: &mut Context<Self>) {
        if self.layout_finished {
            return;
        }
        self.pending_placement.take();
        // Closing the primary first promotes a different writer. Its window
        // must not replace the geometry belonging to the restored primary.
        if !self.secondary_window
            && let Some(placement) = if self.should_save_layout()
                && (!self.closed_windows.is_empty() || self.files.is_empty())
            {
                self.desktop_snapshot(cx).placement
            } else {
                self.placement.clone()
            }
            && let Err(error) = settings::config_file("window.json").and_then(|path| {
                self.layout_writer
                    .advance()
                    .write_placement(path, &placement)
            })
        {
            self.settings_error = Some(error.to_string());
        }
        self.save_layout(cx);
        if self.secondary_window {
            // The last real tab can have moved out of the primary window.
            // Closing its destination first must not leave only a blank desktop.
            if !self.files.is_empty()
                && let Some(main) = Self::other_layout_windows(cx).find(|other| {
                    let w = other.read(cx);
                    w.should_save_layout() && w.files.is_empty() && w.closed_windows.len() < 63
                })
            {
                let saved = self.snapshot(cx);
                main.update(cx, |w, _| w.closed_windows.push(saved));
            }
        } else if let Some(next) =
            Self::other_layout_windows(cx).find(|other| other.read(cx).secondary_window)
        {
            let mut closed = std::mem::take(&mut self.closed_windows);
            if !self.files.is_empty() && self.should_save_layout() && closed.len() < 63 {
                closed.push(self.snapshot(cx));
            }
            next.update(cx, |w, _| {
                w.closed_windows = closed;
                w.secondary_window = false;
                w.layout_writer = self.layout_writer.clone();
            });
        }
        self.layout_finished = true;
    }

    fn should_save_layout(&self) -> bool {
        !self.layout_finished
            && !self.secondary_window
            && self.settings.restore_layout
            // Startup skips the entire layout without its core file pane.
            // An empty recovery window must not replace the previous desktop.
            && itinavis_plugins::enabled(itinavis_plugins::Plugin::Files)
            && !(self.files.is_empty() && self.start_page.is_some())
            && self.settings.read_error.is_none()
            && self.files.is_empty() == self.groups.is_empty()
    }

    pub(crate) fn schedule_layout_save(&mut self, cx: &mut Context<Self>) {
        if self.layout_finished {
            return;
        }
        if self.secondary_window {
            // Defer until both workspace entities are available outside a tab transfer.
            let source = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = source.update(cx, |_, cx| {
                    if let Some(main) =
                        Self::other_layout_windows(cx).find(|w| !w.read(cx).secondary_window)
                    {
                        main.update(cx, |owner, cx| owner.schedule_layout_save(cx));
                    }
                });
            });
            return;
        }
        if !self.should_save_layout() {
            return;
        }
        let wait = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(850));
        self.pending_save = Some(cx.spawn(async move |owner, cx| {
            wait.await;
            let Ok(Some((writer, path, layout))) = owner.update(cx, |w, cx| {
                w.should_save_layout().then(|| {
                    (
                        w.layout_writer.advance(),
                        settings::config_file("workspace.json"),
                        w.desktop_snapshot(cx),
                    )
                })
            }) else {
                return;
            };
            let result = cx
                .background_spawn(async move { writer.write(path?, layout) })
                .await;
            if let Err(e) = result {
                let _ = owner.update(cx, |w, cx| {
                    if w.settings_error.as_deref() != Some(&e.to_string()) {
                        w.settings_error = Some(e.to_string());
                        cx.notify();
                    }
                });
            }
        }));
    }

    pub(crate) fn save_layout(&mut self, cx: &mut Context<Self>) {
        self.pending_save.take();
        if !self.should_save_layout() {
            return;
        }
        if let Err(e) = settings::config_file("workspace.json").and_then(|path| {
            self.layout_writer
                .advance()
                .write(path, self.desktop_snapshot(cx))
        }) {
            self.settings_error = Some(e.to_string());
            cx.notify();
        }
    }

    pub(crate) fn restore_layout(
        &mut self,
        explicit: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.settings.restore_layout
            || self.settings.ask_at_start
            || self.settings.read_error.is_some()
        {
            return false;
        }
        let Some(mut saved) = windows::read_layout() else {
            return false;
        };
        // The default view can change independently of the startup preset.
        // Existing tabs retain their own navigation and pane arrangement.
        if explicit {
            saved.use_launch_folder();
        }
        self.restore_desktop(saved, false, win, cx);
        true
    }

    pub(crate) fn restore_desktop(
        &mut self,
        mut saved: SavedLayout,
        offline: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mode = view::WorkMode::Files;
        self.solo = false;
        for extra in std::mem::take(&mut saved.others) {
            let open = self.open_saved_window(&extra, cx);
            cx.spawn(async move |owner, cx| match open.await {
                Ok((handle, w)) => {
                    let _ = handle.update(cx, |_, win, cx| {
                        w.update(cx, |w, cx| w.install_layout(extra, offline, win, cx))
                    });
                }
                Err(e) => {
                    let _ = owner.update(cx, |w, cx| {
                        w.notice = Some(e.to_string());
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        self.install_layout(saved, offline, win, cx);
    }

    fn open_saved_window(
        &self,
        saved: &SavedLayout,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<Self>)>> {
        let (bounds, display) = saved.placement.as_ref().and_then(|p| p.bounds(cx)).unzip();
        // install_layout creates the saved panes. Never open a temporary
        // directory first, especially when restoring an intentionally empty window.
        Self::open_native_window(self.local.clone(), bounds, display, true, cx)
    }

    fn install_layout(
        &mut self,
        saved: SavedLayout,
        named: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.files.clear();
        self.restore_plugin_sections(&saved.pinned_plugin_sections);
        if saved.groups.is_empty() {
            self.reset_empty_window(win, cx);
            self.restore_servers(saved.server_view, saved.servers_pinned, win, cx);
            return;
        }
        self.layout = saved.layout;
        self.ratios = saved.ratios;
        self.next_id = saved.groups.keys().max().copied().unwrap_or_default() + 1;
        self.groups.clear();
        let mut sources = Vec::new();
        for (pane, group) in saved.groups {
            let mut tabs = Vec::new();
            for (ix, tab) in group.tabs.into_iter().enumerate() {
                let id = if ix == 0 {
                    pane
                } else {
                    self.next_id += 1;
                    self.next_id - 1
                };
                tabs.push(id);
                sources.push((id, tab));
            }
            self.groups.insert(
                pane,
                Group {
                    active: tabs[group.selected],
                    tabs,
                    scroll: Default::default(),
                    marked: Default::default(),
                    anchor: None,
                    pane_press: None,
                    lifts: Default::default(),
                },
            );
        }
        self.active = self.groups[&saved.active].active;
        self.recent = vec![self.active];
        let mut terminals = Vec::new();
        let names = settings::config_file("ssh-profiles.json")
            .and_then(|path| remote::profile_labels(&path))
            .unwrap_or_default();
        for (id, tab) in sources {
            if let Some(mut resume) = tab.resume {
                resume.refresh_profile(&names);
                let auto =
                    !named && matches!(resume, Resume::Local { .. }) && resume.blocker().is_none();
                if auto || tab.linked_files.is_some() {
                    terminals.push((id, tab.linked_files, auto));
                }
                self.add_files(id, remote::channels::terminal_location(), win, cx);
                let slot = self.files.get_mut(&id).unwrap();
                slot.pane.update(cx, |p, cx| {
                    p.set_design(tab.design, cx);
                    p.set_navigation(tab.navigation, cx);
                    p.set_path_locked(tab.locked, cx);
                    if matches!(
                        resume,
                        Resume::Server { files: true, .. } | Resume::AddonFiles { .. }
                    ) && let Some(remote) = tab.columns
                    {
                        let mut columns = p.columns().clone();
                        columns.remote = remote;
                        p.set_columns(columns, cx);
                    }
                });
                if matches!(resume, Resume::AddonFiles { .. }) || tab.linked_files.is_some() {
                    slot.resume_view = Some(Box::new(ResumeView {
                        filter: tab.filter,
                        filter_mode: tab
                            .filter_mode
                            .unwrap_or(itinavis_files_ui::FilterMode::EXACT),
                        position: tab.position,
                        linked_files: None,
                    }));
                }
                slot.resume = Some(resume);
                slot.title = tab.title;
                slot.pinned = tab.pinned;
                continue;
            }
            let path = tab.path.filter(|p| restorable(p));
            let restored = path.is_some();
            let folder = path.map_or_else(|| self.local.clone(), |p| self.local.at(p));
            self.add_files(id, folder, win, cx);
            let slot = self.files.get_mut(&id).unwrap();
            slot.title = tab.title.filter(|_| restored);
            slot.pinned = tab.pinned && restored;
            slot.pane.update(cx, |p, cx| {
                p.set_navigation(tab.navigation, cx);
                p.set_design(tab.design, cx);
                if restored {
                    if let Some(local) = tab.columns {
                        let mut columns = p.columns().clone();
                        columns.local = local;
                        p.set_columns(columns, cx);
                    }
                    if !tab.filter.is_empty() {
                        p.set_filter_with_mode(
                            &tab.filter,
                            tab.filter_mode
                                .unwrap_or(itinavis_files_ui::FilterMode::EXACT),
                            cx,
                        );
                    }
                    p.restore_position(tab.position, cx);
                }
                p.set_path_locked(tab.locked && restored, cx);
            });
        }
        for (id, linked, auto) in terminals {
            let files = linked
                .and_then(|(group, i)| self.groups.get(&group)?.tabs.get(i))
                .and_then(|tab| self.files.get(tab))
                .filter(|slot| slot.resume.is_none())
                .map(|slot| slot.pane.entity_id());
            if let Some(view) = self
                .files
                .get_mut(&id)
                .and_then(|slot| slot.resume_view.as_mut())
            {
                view.linked_files = files;
            }
            if auto {
                self.restore_local_terminal(id, files, win, cx);
            }
        }
        self.restore_servers(saved.server_view, saved.servers_pinned, win, cx);
        cx.notify();
    }
}

fn restorable(path: &std::path::Path) -> bool {
    settings::saved_local_path(path).is_some()
}
