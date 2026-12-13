use super::*;
use itinavis_files_ui::Navigation;
use std::io;

pub(super) trait Channels: Send + Sync {
    fn is_closed(&self) -> bool {
        false
    }
    fn gateway(&self) -> Option<Connection> {
        None
    }
    fn terminal(&self, emulation: Emulation) -> Result<itinavis_ssh::Terminal, ConnectError>;
    fn files(&self) -> Result<Location, ConnectError>;
}

impl Channels for Connection {
    fn is_closed(&self) -> bool {
        Connection::is_closed(self)
    }
    fn gateway(&self) -> Option<Connection> {
        Some(self.clone())
    }
    fn terminal(&self, emulation: Emulation) -> Result<itinavis_ssh::Terminal, ConnectError> {
        self.terminal_with_type(emulation)
    }

    fn files(&self) -> Result<Location, ConnectError> {
        Connection::files(self)
    }
}

#[cfg(test)]
impl Live {
    pub(crate) fn for_test(title: &str, folder: Location) -> Arc<Self> {
        Self::for_test_connection(title, folder, Arc::default())
    }

    pub(super) fn for_test_connection(
        title: &str,
        folder: Location,
        closed: Arc<std::sync::atomic::AtomicBool>,
    ) -> Arc<Self> {
        struct NoNetwork(Arc<std::sync::atomic::AtomicBool>);
        impl Channels for NoNetwork {
            fn is_closed(&self) -> bool {
                self.0.load(std::sync::atomic::Ordering::Relaxed)
            }
            fn terminal(&self, _: Emulation) -> Result<itinavis_ssh::Terminal, ConnectError> {
                panic!("session navigation must not request a new terminal")
            }
            fn files(&self) -> Result<Location, ConnectError> {
                panic!("session navigation must not reopen an existing SFTP channel")
            }
        }
        Arc::new(Self {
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
    pub(super) fn bind_session(
        &mut self,
        id: tabs::TabId,
        session: Arc<Live>,
        bookmarks: bookmarks::Scope,
        terminal: Option<itinavis_ssh::Terminal>,
        terminal_tab: bool,
        cx: &mut Context<Self>,
    ) {
        let shell = terminal.map(|terminal| {
            let parent = cx.weak_entity();
            let shell = cx.new(|cx| Shell::new(terminal, session.title.clone(), parent, cx));
            let scheme = session.prefs.scheme().unwrap_or(self.settings.scheme);
            shell.update(cx, |s, cx| {
                s.set_scheme(scheme, cx);
                if !terminal_tab {
                    s.linked_files = Some(self.files[&id].pane.entity_id());
                }
            });
            shell
        });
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
                p.set_columns(columns, cx);
            }
        });
        slot.session = Some(session);
        slot.terminal_tab = terminal_tab;
        slot.bookmarks = bookmarks;
        slot.shell = shell;
    }

    pub(crate) fn open_terminal(
        &mut self,
        id: tabs::TabId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_channel(id, true, None, win, cx);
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
        let Some(session) = slot.session.as_ref() else {
            return;
        };
        if !session.has_terminal() {
            return;
        }
        let target = if slot.shell.is_some() {
            Some(id)
        } else {
            self.files
                .iter()
                .find(|(_, s)| {
                    s.belongs_to(session)
                        && s.shell.as_ref().is_some_and(|shell| {
                            shell.read(cx).linked_files == Some(slot.pane.entity_id())
                        })
                })
                .map(|(&id, _)| id)
        };
        if let Some(target) = target {
            self.select_tab(target, win, cx);
            self.focus_command(win, cx);
        } else {
            self.open_terminal(id, win, cx);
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
    fn terminal_target(&self, id: PaneId, cx: &App) -> Option<PaneId> {
        let source = self.files.get(&id)?;
        if !source.terminal_tab {
            return Some(id);
        }
        let linked = source.shell.as_ref()?.read(cx).linked_files?;
        self.files.iter().find_map(|(&target, slot)| {
            if slot.pane.entity_id() != linked || slot.terminal_tab || slot.resume.is_some() {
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
            && !(self.files[&id].session.is_none() && terminal::network_path(&path))
            && self.groups[&self.group(target)].active == target
        {
            let pane = &self.files[&target].pane;
            if pane.read(cx).folder().path != path && !pane.read(cx).path_locked() {
                pane.update(cx, |p, cx| p.go_to(path, cx));
            }
        }
    }

    fn shell_files(&mut self, id: PaneId, both: bool, win: &mut Window, cx: &mut Context<Self>) {
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let Some(shell) = slot.shell.clone() else {
            return;
        };
        let view = shell.read(cx);
        if view.locked() || view.loading_files || !view.has_files() {
            return;
        }
        let path = match view.reported_folder() {
            Ok(Some(path)) => Some(path),
            Ok(None) => {
                self.notice = Some(label("terminal_initial_dir"));
                view.local_folder()
            }
            Err(error) => {
                self.notice = Some(label(error));
                cx.notify();
                if slot.session.is_none() {
                    return;
                }
                None
            }
        };
        if slot.session.is_none() {
            let Some(path) = path.as_ref() else { return };
            if terminal::network_path(path) {
                let path = path.clone();
                let owner = cx.weak_entity();
                win.open_alert_dialog(cx, move |dialog, _, _| {
                    let owner = owner.clone();
                    let shell = shell.clone();
                    let path = path.clone();
                    dialog
                        .confirm()
                        .title(label("terminal_network_dir"))
                        .description(path.display().to_string())
                        .button_props(commands::buttons("open"))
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
        let target = if let Some(target) = self.terminal_target(id, cx) {
            if self.locked(target, cx) {
                self.notice = Some(label("terminal_locked"));
                cx.notify();
                return;
            }
            let pane = &self.files[&target].pane;
            if let Some(path) = path
                && pane.read(cx).folder().path != path
            {
                pane.update(cx, |p, cx| p.go_to(path, cx));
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
        if self.locked(id, cx) {
            return;
        }
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let Some(live) = slot.session.clone() else {
            self.clone_local_terminal(id, split, win, cx);
            return;
        };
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
                    .ok_or(ConnectError::Rejected("No terminal for this storage"))?
                    .terminal(session.prefs.emulation.unwrap_or_default())
                    .map(|t| (terminal_location(), Some(t)));
            }
            if session.files.get().is_none() {
                let mut files = session
                    .connection
                    .as_ref()
                    .ok_or(ConnectError::Rejected("Files unavailable"))?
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
                match result {
                    Ok((mut folder, shell)) => {
                        if !terminal
                            && let Some(view) = &origin
                            && let Ok(Some(path)) = view.read(cx).reported_folder()
                        {
                            folder.path = path;
                        }
                        if terminal && let Some(axis) = split {
                            w.dismiss_preview();
                            w.solo = false;
                            let tab = w.split_leaf(id, axis);
                            w.add_files(tab, folder, win, cx);
                            w.activate(tab, cx);
                        } else {
                            w.create_tab(id, Some(folder), win, cx);
                        }
                        w.bind_session(w.active, live, bookmarks, shell, terminal, cx);
                        if terminal {
                            if !w.files[&id].terminal_tab
                                && let Some(view) = w.shell()
                            {
                                view.update(cx, |s, _| s.linked_files = Some(source));
                            }
                            w.focus_command(win, cx);
                        } else if let Some(view) = &origin {
                            let tab = w.active;
                            let files = w.files[&tab].pane.entity_id();
                            view.update(cx, |s, _| s.linked_files = Some(files));
                            if let Some(axis) = split {
                                w.solo = false;
                                w.separate_terminal(id, tab, axis, win, cx);
                                w.select_tab(tab, win, cx);
                            }
                        }
                    }
                    Err(error) => {
                        w.notice = Some(format!("{} · {error}", label("connection_error")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn terminal_tab_view(&self, id: tabs::TabId, cx: &Context<Self>) -> AnyElement {
        let shell = self.files[&id].shell.as_ref().unwrap();
        let local = self.files[&id].session.is_none();
        let files =
            shell.read(cx).has_files() && !shell.read(cx).loading_files && !shell.read(cx).locked();
        let focus = shell.read(cx).focus.clone();
        div()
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
                if !key.modifiers.control {
                    return;
                }
                if key.modifiers.alt && key.key == "p" {
                    w.local_terminal_dialog(id, win, cx);
                } else if key.modifiers.alt && key.key == "l" {
                    w.environment_dialog(view::Purpose::Startup, win, cx);
                } else if key.key == "tab" {
                    w.cycle_tab(if key.modifiers.shift { -1 } else { 1 }, win, cx);
                } else if key.modifiers.shift {
                    match key.key.as_str() {
                        "p" => w.colors_dialog(win, cx),
                        "m" => w.send_dialog(win, cx),
                        "l" => w.environment_dialog(view::Purpose::Current, win, cx),
                        "f" | "up" => w.open_linked_files(id, win, cx),
                        "enter" => w.toggle_full(win, cx),
                        "t" => w.open_terminal(id, win, cx),
                        _ => return,
                    }
                } else {
                    return;
                }
                cx.stop_propagation();
            }))
            .child(
                div()
                    .h_8()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_1()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .child(shell.read(cx).title.clone()),
                    )
                    .child(
                        Button::new(("term-files", id))
                            .disabled(!files)
                            .small()
                            .ghost()
                            .tooltip(format!("{}  Ctrl+Shift+F", label("shell_files_hint")))
                            .label(label(if local { "files" } else { "server_files" }))
                            .on_click(
                                cx.listener(move |w, _, win, cx| w.open_linked_files(id, win, cx)),
                            ),
                    )
                    .child(
                        Button::new(("term-both", id))
                            .disabled(!files)
                            .small()
                            .ghost()
                            .icon(if shell.read(cx).file_axis == SplitAxis::Rows {
                                IconName::PanelBottom
                            } else {
                                IconName::PanelRight
                            })
                            .accessibility_label(label("server_both"))
                            .tooltip(label("server_both"))
                            .on_click(cx.listener(move |w, _, win, cx| {
                                w.show_files_and_terminal(id, win, cx)
                            })),
                    )
                    .child(
                        Button::new(("term-new", id))
                            .small()
                            .ghost()
                            .icon(assets::IconName::Plus)
                            .accessibility_label(label(if local {
                                "local_terminal_clone"
                            } else {
                                "server_new_terminal"
                            }))
                            .tooltip(label(if local {
                                "local_terminal_clone"
                            } else {
                                "server_new_terminal"
                            }))
                            .on_click(
                                cx.listener(move |w, _, win, cx| w.open_terminal(id, win, cx)),
                            ),
                    )
                    .child(
                        Button::new(("term-max", id))
                            .small()
                            .ghost()
                            .label(label("maximize"))
                            .on_click(cx.listener(move |w, _, win, cx| {
                                w.activate(id, cx);
                                w.toggle_full(win, cx);
                            })),
                    ),
            )
            .child(div().min_h_0().flex_1().child(shell.clone()))
            .into_any_element()
    }
}

impl FileSlot {
    pub(crate) fn belongs_to(&self, session: &Arc<Live>) -> bool {
        self.session
            .as_ref()
            .is_some_and(|live| Arc::ptr_eq(live, session))
    }
}
