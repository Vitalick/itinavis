use super::*;
use itinavis_files_ui::Navigation;
use std::io;

pub(super) trait Channels: Send + Sync {
    fn gateway(&self) -> Option<Connection> {
        None
    }
    fn terminal(&self, emulation: Emulation) -> Result<itinavis_ssh::Terminal, ConnectError>;
    fn files(&self) -> Result<Location, ConnectError>;
}

impl Channels for Connection {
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
        struct NoNetwork;
        impl Channels for NoNetwork {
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
            connection: Some(Box::new(NoNetwork)),
            prefs: Preferences::default(),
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
            shell.update(cx, |s, cx| s.set_scheme(scheme, cx));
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
                .find(|(_, s)| s.shell.is_some() && s.belongs_to(session))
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
        if self.locked(id, cx) {
            return;
        }
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let Some(session) = slot.session.as_ref() else {
            if let Some(path) = slot.shell.as_ref().and_then(|s| s.read(cx).local_folder()) {
                self.expanded = false;
                self.create_tab(id, Some(self.local.at(path)), win, cx);
            }
            return;
        };
        if let Some((&target, _)) = self
            .files
            .iter()
            .find(|(_, s)| !s.terminal_tab && s.belongs_to(session))
        {
            self.select_tab(target, win, cx);
        } else {
            self.open_channel(id, false, None, win, cx);
        }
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
                if !w.files.get(&id).is_some_and(|s| s.belongs_to(&live)) {
                    return;
                }
                match result {
                    Ok((folder, shell)) => {
                        if let Some(axis) = split {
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
                            w.focus_command(win, cx);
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
        let files = shell.read(cx).has_files();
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
                } else if key.key == "tab" {
                    w.cycle_tab(if key.modifiers.shift { -1 } else { 1 }, win, cx);
                } else if key.modifiers.shift {
                    match key.key.as_str() {
                        "p" => w.colors_dialog(win, cx),
                        "m" => w.send_dialog(win, cx),
                        "f" | "up" => w.open_linked_files(id, win, cx),
                        "enter" => {
                            w.expanded = true;
                            cx.notify();
                        }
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
                            .label(label(if local { "files" } else { "server_files" }))
                            .on_click(
                                cx.listener(move |w, _, win, cx| w.open_linked_files(id, win, cx)),
                            ),
                    )
                    .child(
                        Button::new(("term-new", id))
                            .small()
                            .ghost()
                            .icon(assets::IconName::Plus)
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
