use super::*;
use itinavis_files_ui::Navigation;
use std::io;

#[cfg(test)]
mod tests;

enum ChannelRequest {
    Files,
    Terminal,
    TerminalHere(PathBuf),
    Draft(PathBuf, SharedString),
}

pub(super) trait Channels: Send + Sync {
    fn is_closed(&self) -> bool {
        false
    }
    fn gateway(&self) -> Option<Connection> {
        None
    }
    fn terminal(&self, prefs: &Preferences) -> Result<itinavis_ssh::Terminal, ConnectError>;
    fn files(&self) -> Result<Location, ConnectError>;
    fn sudo_files(&self) -> Result<itinavis_ssh::SudoAccess, ConnectError> {
        Err(ConnectError::SudoUnavailable)
    }
}

impl Channels for Connection {
    fn is_closed(&self) -> bool {
        Connection::is_closed(self)
    }
    fn gateway(&self) -> Option<Connection> {
        Some(self.clone())
    }
    fn terminal(&self, prefs: &Preferences) -> Result<itinavis_ssh::Terminal, ConnectError> {
        let dimensions = prefs.dimensions();
        self.terminal_with_size(
            prefs.emulation.unwrap_or_default(),
            dimensions.cols,
            dimensions.rows,
        )
    }

    fn files(&self) -> Result<Location, ConnectError> {
        Connection::files(self)
    }
    fn sudo_files(&self) -> Result<itinavis_ssh::SudoAccess, ConnectError> {
        self.request_sudo_files()
    }
}

#[cfg(test)]
impl Live {
    pub(crate) fn for_test(title: &str, folder: Location) -> Arc<Self> {
        Self::for_test_connection(title, folder, Arc::default())
    }

    pub(crate) fn for_test_connection(
        title: &str,
        folder: Location,
        closed: Arc<std::sync::atomic::AtomicBool>,
    ) -> Arc<Self> {
        struct NoNetwork(Arc<std::sync::atomic::AtomicBool>);
        impl Channels for NoNetwork {
            fn is_closed(&self) -> bool {
                self.0.load(std::sync::atomic::Ordering::Relaxed)
            }
            fn terminal(&self, _: &Preferences) -> Result<itinavis_ssh::Terminal, ConnectError> {
                panic!("session navigation must not request a new terminal")
            }
            fn files(&self) -> Result<Location, ConnectError> {
                panic!("session navigation must not reopen an existing SFTP channel")
            }
        }
        Arc::new(Self {
            name: title.into(),
            title: title.into(),
            profile: Some(1),
            files: OnceLock::from(folder),
            connection: Some(Box::new(NoNetwork(closed))),
            prefs: Preferences::default(),
            diagnostics: Default::default(),
        })
    }
}

// A terminal-only tab uses the usual layout, without mounting any local or SFTP folder.
struct TerminalView;

impl itinavis_files::FileSource for TerminalView {
    fn is_remote(&self) -> bool {
        true
    }
    fn list(&self, _: &std::path::Path) -> io::Result<Vec<itinavis_files::Entry>> {
        Ok(Vec::new())
    }
    fn open(&self, _: &std::path::Path) -> io::Result<Box<dyn io::Read + Send>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub(crate) fn terminal_location() -> Location {
    Location {
        source: Arc::new(TerminalView),
        path: "/".into(),
    }
}

impl Workspace {
    /// A successful combined login creates two real tabs. Reuse an existing
    /// terminal group when opening several profiles together, keeping each
    /// terminal bound to its own file pane rather than to the group index.
    pub(crate) fn install_channels(
        &mut self,
        id: PaneId,
        live: Arc<Live>,
        bookmarks: bookmarks::Scope,
        terminal: Option<impl itinavis_terminal::Session + 'static>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> PaneId {
        let Some(terminal) = terminal else {
            self.bind_session(id, live, bookmarks, None, cx);
            return id;
        };
        let shell = self.session_shell(terminal, &live, cx);
        if live.files.get().is_none() {
            self.bind_session(id, live, bookmarks, Some(shell), cx);
            return id;
        }

        let group = self.group(id);
        let target = self.files.iter().find_map(|(&tab, slot)| {
            if !slot.terminal_tab || slot.session.is_none() || self.group(tab) == group {
                return None;
            }
            let peer = self.terminal_target(tab, cx)?;
            (self.group(peer) == group).then(|| self.group(tab))
        });
        let tab = if let Some(target) = target {
            let tab = self.next_id;
            self.next_id += 1;
            self.groups.get_mut(&target).unwrap().tabs.push(tab);
            tab
        } else {
            self.split_leaf(id, shell.read(cx).file_axis)
        };
        self.add_files(tab, terminal_location(), win, cx);
        shell.update(cx, |s, _| {
            s.linked_files = Some(self.files[&id].pane.entity_id())
        });
        self.bind_session(id, live.clone(), bookmarks.clone(), None, cx);
        self.bind_session(tab, live, bookmarks, Some(shell), cx);
        tab
    }

    fn session_shell(
        &self,
        terminal: impl itinavis_terminal::Session + 'static,
        session: &Live,
        cx: &mut Context<Self>,
    ) -> Entity<Shell> {
        let parent = cx.weak_entity();
        let shell = cx.new(|cx| {
            Shell::with_dimensions(
                terminal,
                session.title.clone(),
                parent,
                session.prefs.dimensions(),
                cx,
            )
        });
        let (scheme, appearance) = session.prefs.resolved_appearance(&self.settings, cx);
        shell.update(cx, |s, cx| {
            s.set_terminal_options(session.prefs.keymap.clone(), session.prefs.logging);
            s.set_appearance(scheme, appearance, cx);
            s.configure_terminal(&self.settings, cx);
        });
        shell
    }

    pub(super) fn bind_session(
        &mut self,
        id: tabs::TabId,
        session: Arc<Live>,
        bookmarks: bookmarks::Scope,
        shell: Option<Entity<Shell>>,
        cx: &mut Context<Self>,
    ) {
        let terminal_tab = shell.is_some();
        let slot = self.files.get_mut(&id).unwrap();
        slot.pane.update(cx, |p, cx| {
            p.set_server_name(session.title.clone(), cx);
            if !terminal_tab && let Some(view) = session.prefs.view {
                p.set_navigation(
                    match view {
                        FileView::Detail | FileView::Brief => Navigation::Panels,
                        FileView::Tree => Navigation::Tree,
                        FileView::Columns => Navigation::Columns,
                    },
                    cx,
                );
                // This profile's format must not change its neighboring tabs.
                let mut columns = p.columns().clone();
                columns.remote.brief = view == FileView::Brief;
                columns.remote.layout = itinavis_files_ui::FileLayout::List;
                p.set_columns(columns, cx);
            }
        });
        slot.session = Some(session);
        slot.terminal_tab = terminal_tab;
        slot.bookmarks = bookmarks;
        slot.shell = shell;
        self.number_connection_tab(id);
    }

    pub(crate) fn open_terminal(
        &mut self,
        id: tabs::TabId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_channel(id, true, None, win, cx);
    }

    pub(crate) fn linked_shell(&self, id: PaneId, cx: &App) -> Option<PaneId> {
        let files = self.files.get(&id)?;
        let pane = files.pane.entity_id();
        self.recent
            .iter()
            .rev()
            .copied()
            .chain(self.files.keys().copied())
            .find(|&tab| {
                self.files
                    .get(&tab)
                    .and_then(|s| s.shell.as_ref())
                    .is_some_and(|shell| {
                        let s = shell.read(cx);
                        s.running()
                            && !s.locked()
                            && s.linked_files == Some(pane)
                            && self.terminal_target(tab, cx) == Some(id)
                    })
            })
    }

    pub(crate) fn linked_terminal(
        &mut self,
        id: tabs::TabId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        if slot.resume.is_some() || slot.attempt.is_some() {
            return;
        }
        if let Some(target) = self.linked_shell(id, cx) {
            self.select_tab(target, win, cx);
        } else if slot.terminal_tab {
            self.select_tab(id, win, cx);
        } else if slot.session.as_ref().is_some_and(|s| s.has_terminal()) {
            self.open_terminal(id, win, cx);
        } else if slot.session.is_none() && !slot.pane.read(cx).folder().source.is_remote() {
            self.local_terminal_here(id, win, cx);
        }
    }

    pub(crate) fn can_cd_here(&self, id: PaneId, cx: &App) -> bool {
        self.files.get(&id).is_some_and(|slot| {
            !slot.terminal_tab
                && slot.resume.is_none()
                && slot.attempt.is_none()
                && slot.pane.read(cx).ready()
                && slot.pane.read(cx).folder().source.archive_file().is_none()
                && match &slot.session {
                    Some(session) => session.has_terminal() && !session.disconnected(),
                    None => self.linked_shell(id, cx).is_some(),
                }
        })
    }

    /// Only prepare the command for review. In particular, never infer a
    /// command destination from another tab with the same connection name.
    pub(crate) fn prepare_ssh_line(
        &mut self,
        id: PaneId,
        text: SharedString,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.trim().is_empty()
            || !self.ssh_line_matches(id, &text, cx)
            || self.dispatch_blocked(cx)
            || self.sending_commands(cx)
        {
            return;
        }
        if let Some(target) = self.linked_shell(id, cx) {
            self.select_tab(target, win, cx);
            self.finish_ssh_line(id, text, win, cx);
            return;
        }
        let Some(slot) = self.files.get_mut(&id) else {
            return;
        };
        let Some(line) = slot.command.as_mut() else {
            return;
        };
        if line.opening_ssh {
            return;
        }
        line.opening_ssh = true;
        let path = slot.pane.read(cx).folder().path.clone();
        self.request_channel(id, ChannelRequest::Draft(path, text), None, win, cx);
        cx.notify();
    }

    pub(crate) fn cd_here_button(id: PaneId) -> Button {
        Button::new(("tab-cd", id))
            .small()
            .compact()
            .ghost()
            .icon(assets::IconName::Terminal)
            .label("cd")
            .accessibility_label(label("terminal.directory.cd_here"))
            .tooltip(label("terminal.directory.cd_here_hint"))
    }

    /// Only this explicit action may propose a command. Switching focus to a
    /// terminal must never type into the prompt.
    pub(crate) fn cd_here(&mut self, id: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        if !self.can_cd_here(id, cx) {
            return;
        }
        if let Some(target) = self.linked_shell(id, cx) {
            self.select_tab(target, win, cx);
            self.terminal_to_pane(target, win, cx);
        } else {
            self.activate(id, cx);
            let path = self.files[&id].pane.read(cx).folder().path.clone();
            self.request_channel(id, ChannelRequest::TerminalHere(path), None, win, cx);
        }
    }

    pub(crate) fn open_linked_files(
        &mut self,
        id: tabs::TabId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shell_files(id, false, win, cx);
    }

    /// Switching focus doesn't ask the shell to report its current directory.
    pub(crate) fn focus_files(&mut self, id: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        if !self.terminal_files_enabled(id) {
            self.notice = Some(label("plugins.unavailable"));
            cx.notify();
            return;
        }
        let Some(shell) = self.files.get(&id).and_then(|slot| slot.shell.as_ref()) else {
            return;
        };
        let view = shell.read(cx);
        if view.locked() || view.loading_files || !view.has_files() {
            return;
        }
        if let Some(target) = self.terminal_target(id, cx) {
            self.select_tab(target, win, cx);
        } else if self.files[&id].session.is_some() {
            self.open_channel(id, false, None, win, cx);
        } else if matches!(view.reported_folder(), Ok(Some(_))) {
            self.open_linked_files(id, win, cx);
        } else if let Some(path) = view.local_start() {
            self.show_terminal_folder(id, Some(path), false, win, cx);
            self.notice = Some(label("terminal.directory.initial_dir"));
        }
    }

    pub(crate) fn show_files_and_terminal(
        &mut self,
        id: PaneId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shell_files(id, true, win, cx);
    }

    // Bind by entity, not by position or folder path. Closing, replacing or
    // moving a tab cannot redirect a shell into an unrelated pane.
    pub(crate) fn terminal_target(&self, id: PaneId, cx: &App) -> Option<PaneId> {
        let source = self.files.get(&id)?;
        if !source.terminal_tab || source.attempt.is_some() {
            return None;
        }
        let linked = source.shell.as_ref()?.read(cx).linked_files?;
        self.files.iter().find_map(|(&target, slot)| {
            if slot.pane.entity_id() != linked
                || slot.terminal_tab
                || slot.resume.is_some()
                || slot.attempt.is_some()
            {
                return None;
            }
            let valid = match &source.session {
                Some(remote) => slot.belongs_to(remote),
                None => slot.session.is_none() && !slot.pane.read(cx).folder().source.is_remote(),
            };
            valid.then_some(target)
        })
    }

    pub(crate) fn follow_terminal_directory(
        &mut self,
        shell: &Entity<Shell>,
        cx: &mut Context<Self>,
    ) {
        let Some((&id, _)) = self
            .files
            .iter()
            .find(|(_, s)| s.shell.as_ref() == Some(shell))
        else {
            return;
        };
        let Ok(Some(path)) = shell.read(cx).reported_folder() else {
            return;
        };
        if let Some(target) = self.terminal_target(id, cx)
            && !self.locked(target, cx)
            // Only explicit user navigation may change a privileged file pane.
            && !self.files[&target].is_elevated(cx)
            && !(self.files[&id].session.is_none() && terminal::network_path(&path))
            && self.groups[&self.group(target)].active == target
        {
            let pane = &self.files[&target].pane;
            if pane.read(cx).folder().source.archive_file().is_none()
                && pane.read(cx).folder().path != path
                && !pane.read(cx).path_locked()
            {
                pane.update(cx, |p, cx| p.go_to(path, cx));
            }
        }
    }

    fn terminal_files_enabled(&self, id: PaneId) -> bool {
        self.files.get(&id).is_some_and(|slot| {
            enabled(if slot.session.is_some() {
                Plugin::Sftp
            } else {
                Plugin::Files
            })
        })
    }

    fn shell_files(&mut self, id: PaneId, both: bool, win: &mut Window, cx: &mut Context<Self>) {
        if !self.terminal_files_enabled(id) {
            self.notice = Some(label("plugins.unavailable"));
            cx.notify();
            return;
        }
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let Some(shell) = slot.shell.clone() else {
            return;
        };
        let remote = slot.session.is_some();
        self.activate(id, cx);
        let view = shell.read(cx);
        if view.locked() || view.loading_files || !view.has_files() {
            return;
        }
        let path = match view.reported_folder() {
            Ok(Some(path)) => Some(path),
            _ if both => {
                // A request for a panel must always work, even in a full-screen TUI.
                // Keep its last location or use the session's default directory.
                if self.terminal_target(id, cx).is_some() {
                    None
                } else {
                    self.notice = Some(label("terminal.directory.initial_dir"));
                    view.local_start()
                }
            }
            _ => {
                self.query_terminal_folder(id, win, cx);
                return;
            }
        };
        if !remote
            && let Some(path) = path.as_ref()
            && terminal::network_path(path)
        {
            let path = path.clone();
            let owner = cx.weak_entity();
            win.open_alert_dialog(cx, move |dialog, _, _| {
                let owner = owner.clone();
                let shell = shell.clone();
                let path = path.clone();
                dialog
                    .confirm()
                    .title(label("terminal.directory.network_dir"))
                    .description(path.display().to_string())
                    .footer(commands::buttons("common.open"))
                    .on_ok(move |_, win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            if w.files.get(&id).and_then(|s| s.shell.as_ref()) == Some(&shell)
                                && !w.locked(id, cx)
                                && shell.read(cx).local_folder().as_ref() == Some(&path)
                            {
                                w.show_terminal_folder(id, Some(path.clone()), both, win, cx);
                            }
                        });
                        true
                    })
            });
            return;
        }
        self.show_terminal_folder(id, path, both, win, cx);
    }

    fn show_terminal_folder(
        &mut self,
        id: PaneId,
        path: Option<PathBuf>,
        both: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = self.files[&id].shell.clone().unwrap();
        let axis = shell.read(cx).file_axis;
        self.expanded = false;
        let target = if let Some(target) = self.terminal_target(id, cx).filter(|target| {
            let pane = self.files[target].pane.read(cx);
            !pane.path_locked() || path.as_ref().is_none_or(|p| *p == pane.folder().path)
        }) {
            if self.locked(target, cx) {
                self.notice = Some(label("terminal.lock.locked"));
                cx.notify();
                return;
            }
            let pane = &self.files[&target].pane;
            if let Some(path) = path
                && (pane.read(cx).folder().source.archive_file().is_some()
                    || pane.read(cx).folder().path != path)
            {
                pane.update(cx, |p, cx| p.go_to_host(path, cx));
            }
            target
        } else if self.files[&id].session.is_some() {
            self.open_channel(id, false, both.then_some(axis), win, cx);
            return;
        } else if let Some(path) = path {
            self.create_tab(id, Some(self.local.at(path)), win, cx);
            let files = self.files[&self.active].pane.entity_id();
            shell.update(cx, |s, _| s.linked_files = Some(files));
            self.active
        } else {
            return;
        };
        if both && target != id {
            self.solo = false;
            if self.group(id) == self.group(target) {
                self.separate_terminal(id, target, axis, win, cx);
            } else {
                self.activate(id, cx);
            }
        }
        self.select_tab(target, win, cx);
    }

    pub(crate) fn open_channel(
        &mut self,
        id: tabs::TabId,
        terminal: bool,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = if terminal {
            ChannelRequest::Terminal
        } else {
            ChannelRequest::Files
        };
        self.request_channel(id, request, split, win, cx);
    }

    fn request_channel(
        &mut self,
        id: tabs::TabId,
        request: ChannelRequest,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let terminal = !matches!(request, ChannelRequest::Files);
        if self.locked(id, cx) {
            return;
        }
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let Some(live) = slot.session.clone() else {
            if matches!(request, ChannelRequest::Draft(..)) {
                return;
            }
            if enabled(Plugin::LocalTerminal) {
                self.clone_local_terminal(id, split, win, cx);
            } else {
                self.notice = Some(label("plugins.unavailable"));
                cx.notify();
            }
            return;
        };
        if live.has_ssh_transport()
            && ((terminal && !live.has_terminal()) || (!terminal && !enabled(Plugin::Sftp)))
        {
            self.notice = Some(label("plugins.unavailable"));
            cx.notify();
            return;
        }
        if terminal && !live.has_terminal() {
            return;
        }
        let source = slot.pane.entity_id();
        let origin = slot.shell.clone();
        if !terminal && let Some(view) = &origin {
            view.update(cx, |s, _| s.loading_files = true);
            cx.notify();
        }
        let bookmarks = slot.bookmarks.clone();
        let session = live.clone();
        let job = cx.background_spawn(async move {
            if terminal {
                return session
                    .connection
                    .as_ref()
                    .ok_or(ConnectError::Rejected(
                        "No terminal for this storage".into(),
                    ))?
                    .terminal(&session.prefs)
                    .map(|t| (terminal_location(), Some(t)));
            }
            if session.files.get().is_none() {
                let mut files = session
                    .connection
                    .as_ref()
                    .ok_or(ConnectError::Rejected("Files unavailable".into()))?
                    .files()?;
                if let Some(path) = &session.prefs.remote_dir {
                    files.path = path.into();
                }
                let _ = session.files.set(files);
            }
            Ok((session.files.get().unwrap().clone(), None))
        });
        cx.spawn_in(win, async move |w, cx| {
            let result = job.await;
            let _ = w.update_in(cx, |w, win, cx| {
                if matches!(request, ChannelRequest::Draft(..))
                    && let Some(slot) = w.files.get_mut(&id)
                    && slot.pane.entity_id() == source
                    && let Some(line) = &mut slot.command
                {
                    line.opening_ssh = false;
                    cx.notify();
                }
                if !terminal && let Some(view) = &origin {
                    view.update(cx, |s, _| s.loading_files = false);
                    cx.notify();
                }
                if !w.files.get(&id).is_some_and(|s| {
                    s.pane.entity_id() == source && s.belongs_to(&live) && s.shell == origin
                }) || w.locked(id, cx)
                {
                    return;
                }
                if matches!(request, ChannelRequest::Draft(..))
                    && w.active == id
                    && let Err(error) = &result
                {
                    w.notice = Some(format!("{} · {error}", label("ssh.connection_error")));
                    cx.notify();
                    return;
                }
                // A slow SSH channel must not prompt for a different pane,
                // or for a folder visited while the request was in flight.
                if let ChannelRequest::TerminalHere(path) | ChannelRequest::Draft(path, _) =
                    &request
                    && (w.active != id
                        || win.has_active_dialog(cx)
                        || !w.can_cd_here(id, cx)
                        || w.files[&id].pane.read(cx).folder().path != *path)
                {
                    return;
                }
                if let ChannelRequest::Draft(_, text) = &request
                    && (!w.ssh_line_matches(id, text, cx) || w.linked_shell(id, cx).is_some())
                {
                    return;
                }
                match result {
                    Ok((mut folder, shell)) => {
                        if !terminal
                            && let Some(view) = &origin
                            && let Ok(Some(path)) = view.read(cx).reported_folder()
                        {
                            folder.path = path;
                        }
                        if let Some(axis) = split {
                            w.dismiss_preview();
                            w.solo = false;
                            w.expanded = false;
                            let tab = w.split_leaf(id, axis);
                            w.add_files(tab, folder, win, cx);
                            w.activate(tab, cx);
                        } else {
                            w.create_tab(id, Some(folder), win, cx);
                        }
                        let shell = shell.map(|t| {
                            let shell = w.session_shell(t, &live, cx);
                            if let Some(prefs) = w.server_store.terminal_preferences(&live, cx) {
                                let (scheme, appearance) =
                                    prefs.resolved_appearance(&w.settings, cx);
                                shell.update(cx, |s, cx| s.set_appearance(scheme, appearance, cx));
                            }
                            shell
                        });
                        w.bind_session(w.active, live, bookmarks, shell, cx);
                        if terminal {
                            if !w.files[&id].terminal_tab
                                && let Some(view) = w.shell()
                            {
                                view.update(cx, |s, _| s.linked_files = Some(source));
                            }
                            w.focus_command(win, cx);
                            match request {
                                ChannelRequest::TerminalHere(_) => {
                                    w.terminal_to_pane(w.active, win, cx)
                                }
                                ChannelRequest::Draft(_, text) => {
                                    w.finish_ssh_line(id, text, win, cx)
                                }
                                _ => {}
                            }
                        } else if let Some(view) = &origin {
                            let tab = w.active;
                            let files = w.files[&tab].pane.entity_id();
                            view.update(cx, |s, _| s.linked_files = Some(files));
                            w.select_tab(tab, win, cx);
                        }
                    }
                    Err(error) => {
                        w.notice = Some(format!("{} · {error}", label("ssh.connection_error")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn terminal_tab_view(&self, id: tabs::TabId, cx: &Context<Self>) -> AnyElement {
        self.terminal_tab_frame(id, self.files[&id].shell.clone().unwrap(), cx)
    }

    pub(crate) fn terminal_tab_frame(
        &self,
        id: tabs::TabId,
        content: impl IntoElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let shell = self.files[&id].shell.as_ref().unwrap();
        let owner = cx.entity();
        let focus = shell.read(cx).focus.clone();
        div()
            .when(!shell.read(cx).running(), |d| {
                d.key_context(crate::actions::OFFLINE_TAB_CONTEXT)
            })
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, _, win, cx| {
                    w.activate(id, cx);
                    win.focus(&focus, cx);
                }),
            )
            .capture_key_down(cx.listener(move |w, e: &KeyDownEvent, win, cx| {
                let key = &e.keystroke;
                let mods = key.modifiers;
                let command = mods.platform && cx.platform_info().is_mac() && !mods.control;
                if key.key == "tab"
                    && !mods.alt
                    && w.shell().is_some_and(|s| s.read(cx).focus.is_focused(win))
                {
                    if !w.terminal_tab_key(key, win, cx) {
                        return;
                    }
                    win.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if !(command || (mods.control && !mods.platform)) {
                    return;
                }
                if mods.alt && key.key == "p" && enabled(Plugin::LocalTerminal) {
                    w.local_terminal_dialog(id, win, cx);
                } else if mods.alt && key.key == "l" {
                    w.environment_dialog(view::Purpose::Startup, win, cx);
                } else if mods.shift && !mods.alt {
                    match key.key.as_str() {
                        "t" => w.choose_tab(
                            id,
                            (!w.settings.legacy_pane_keys).then_some(SplitAxis::Columns),
                            win,
                            cx,
                        ),
                        "p" => w.colors_dialog(win, cx),
                        "m" => w.send_dialog(win, cx),
                        "l" => w.environment_dialog(view::Purpose::Current, win, cx),
                        "f" if command => w.open_linked_files(id, win, cx),
                        "h" if !cx.platform_info().is_mac() => w.open_linked_files(id, win, cx),
                        "up" => w.focus_files(id, win, cx),
                        "enter" => w.toggle_full(win, cx),
                        _ => return,
                    }
                } else {
                    return;
                }
                win.prevent_default();
                cx.stop_propagation();
            }))
            .child(
                container_query(move |size, win, cx| {
                    let show_labels = size.width >= win.rem_size() * 28.;
                    owner.update(cx, |w, cx| w.render_terminal_header(id, show_labels, cx))
                })
                .h_8()
                .flex_none(),
            )
            .child(div().min_h_0().flex_1().child(content))
            .into_any_element()
    }

    fn render_terminal_header(
        &self,
        id: tabs::TabId,
        show_labels: bool,
        cx: &Context<Self>,
    ) -> Div {
        let shell = self.files[&id].shell.as_ref().unwrap().read(cx);
        let target = self.terminal_target(id, cx);
        let show_files = self.terminal_files_enabled(id) && shell.has_files();
        let files_enabled = !shell.loading_files && !shell.locked();
        let files_visible = !self.expanded
            && !self.solo
            && target.is_some_and(|tab| {
                let group = self.group(tab);
                self.groups[&group].active == tab
                    && !self.preview.as_ref().is_some_and(|p| p.covers(group))
            });
        div()
            .size_full()
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .when(self.expanded && self.files[&id].direct_root(), |bar| {
                bar.child(Self::privilege_badge(id, "ROOT", cx))
            })
            .when(self.expanded, |bar| {
                bar.when_some(self.files[&id].tab_badge(cx), |bar, b| {
                    bar.child(b.view(id, cx))
                })
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .id(("terminal-caption", id))
                    .test_support()
                    .aria_label(self.display_name(id, cx))
                    .child(self.display_name(id, cx))
                    .tooltip(Self::tab_hint(id, cx)),
            )
            .child(
                Button::new(("term-search", id))
                    .small()
                    .ghost()
                    .disabled(shell.locked())
                    .selected(shell.find_open())
                    .toggled(shell.find_open())
                    .icon(assets::IconName::Search)
                    .accessibility_label(label("terminal.history.find"))
                    .tooltip(format!(
                        "{} · {}",
                        label("terminal.history.find"),
                        itinavis::shortcut(Shell::find_shortcut(cx.platform_info().is_mac()))
                    ))
                    .on_click(cx.listener(move |w, _, win, cx| {
                        if let Some(shell) = w.files.get(&id).and_then(|slot| slot.shell.clone()) {
                            shell.update(cx, |s, cx| s.toggle_search(win, cx));
                        }
                    })),
            )
            .when(show_files, |bar| {
                let title = label(if shell.loading_files {
                    "terminal.directory.folder_loading"
                } else {
                    "terminal.shell.files"
                });
                bar.child(
                    Button::new(("term-files", id))
                        .disabled(!files_enabled)
                        .small()
                        .ghost()
                        .icon(assets::IconName::FolderOpen)
                        .loading(shell.loading_files)
                        .accessibility_label(title.clone())
                        .when(show_labels, |b| b.label(title))
                        .tooltip(format!(
                            "{}  {}",
                            label("terminal.shell.files_hint"),
                            itinavis::shortcut(Shell::files_shortcut(cx.platform_info().is_mac()))
                        ))
                        .on_click(
                            cx.listener(move |w, _, win, cx| w.open_linked_files(id, win, cx)),
                        ),
                )
            })
            .when(show_files && target.is_some(), |bar| {
                let title = label("terminal.shell.cd");
                bar.child(
                    Button::new(("term-cd", id))
                        .disabled(!files_enabled || !shell.running())
                        .small()
                        .ghost()
                        .icon(assets::IconName::Terminal)
                        .accessibility_label(title.clone())
                        .when(show_labels, |b| b.label(title))
                        .when(!show_labels, |b| b.compact().label("cd"))
                        .tooltip(label("terminal.shell.cd_hint"))
                        .on_click(
                            cx.listener(move |w, _, win, cx| w.terminal_to_pane(id, win, cx)),
                        ),
                )
            })
            .when(show_files && !files_visible, |bar| {
                bar.child(
                    Button::new(("term-both", id))
                        .disabled(!files_enabled)
                        .small()
                        .ghost()
                        .icon(if shell.file_axis == SplitAxis::Rows {
                            IconName::PanelBottom
                        } else {
                            IconName::PanelRight
                        })
                        .accessibility_label(label("terminal.layout.files_beside"))
                        .tooltip(label("terminal.layout.files_beside"))
                        .on_click(
                            cx.listener(move |w, _, win, cx| {
                                w.show_files_and_terminal(id, win, cx)
                            }),
                        ),
                )
            })
            // The expanded terminal has no strip to anchor the keyboard menu.
            .when(self.expanded && self.tab_popup.is_some(), |bar| {
                bar.child(self.tab_menu_popup(id, div().h_full().w_0(), Anchor::TopRight))
            })
    }
}

impl FileSlot {
    pub(crate) fn belongs_to(&self, session: &Arc<Live>) -> bool {
        self.session
            .as_ref()
            .is_some_and(|live| Arc::ptr_eq(live, session))
    }
}
