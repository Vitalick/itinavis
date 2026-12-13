mod catalog;
pub(super) mod channels;
mod profiles;
mod storage;
use storage::{Login, Storage};

use super::*;
use catalog::{FileView, Mode, Preferences};
use commands::buttons;
use itinavis_ssh::{ConnectError, Connection, Options};
use itinavis_terminal::Emulation;
use std::sync::OnceLock;

pub(super) use profiles::Manager;

pub(crate) fn profile_names(path: &std::path::Path) -> std::io::Result<BTreeMap<u64, String>> {
    Ok(catalog::load(path)?
        .profiles
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Destination {
    Active,
    Tab,
    Neighbor,
    Split,
}

#[derive(Clone)]
pub(super) struct Request {
    via: Option<Connection>,
    interactive: bool,
    storage: Option<Storage>,
    credentials: Option<Login>,
    options: Options,
    profile: Option<u64>,
    prefs: Preferences,
    anchor: tabs::TabId,
    replace: Option<EntityId>,
    target: Destination,
    prompt: bool,
}

impl Request {
    fn title(&self) -> String {
        if let Some(s) = &self.storage {
            return s.title();
        }
        format!(
            "{}@{}:{}",
            self.options.user, self.options.host, self.options.port
        )
    }
}

/// One authenticated connection, shared by its file tabs and independent shells.
pub(super) struct Live {
    pub title: String,
    pub profile: Option<u64>,
    pub files: OnceLock<Location>,
    connection: Option<Box<dyn channels::Channels>>,
    prefs: Preferences,
}

impl Live {
    pub(crate) fn has_terminal(&self) -> bool {
        self.connection.is_some()
    }
}

struct Opened {
    connection: Option<Connection>,
    files: Option<Location>,
    terminal: Option<itinavis_ssh::Terminal>,
}

impl Opened {
    fn connect(
        options: Options,
        mode: Mode,
        emulation: Emulation,
        via: Option<Connection>,
    ) -> Result<Self, ConnectError> {
        let connection = Connection::open_via(options, via.as_ref())?;
        let files = (mode != Mode::Terminal)
            .then(|| connection.files())
            .transpose()?;
        let terminal = (mode != Mode::Files)
            .then(|| connection.terminal_with_type(emulation))
            .transpose()?;
        Ok(Self {
            connection: Some(connection),
            files,
            terminal,
        })
    }
}

impl Workspace {
    pub(crate) fn review_saved_profile(
        &self,
        tab: PaneId,
        id: Option<u64>,
        files: bool,
        terminal: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = Manager::open(self, Some(tab), None, win, cx);
        let mode = match (files, terminal) {
            (true, true) => "server_both",
            (_, true) => "server_terminal",
            _ => "server_files",
        };
        form.update(cx, |m, cx| m.load_saved_tab(id, mode, win, cx));
    }

    pub(super) fn connect_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.connect_at(None, window, cx);
    }

    pub(super) fn connect_at(
        &self,
        tab: Option<tabs::TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Manager::open(self, tab, None, window, cx);
    }

    pub(super) fn servers_visible(&self) -> bool {
        self.servers.is_some()
    }

    pub(super) fn toggle_servers(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.servers.take().is_none() {
            self.servers = Some(Manager::sidebar(self, None, win, cx));
            self.expanded = false;
        }
        win.focus(&self.focus, cx);
        cx.notify();
    }

    fn queue_connections(
        &mut self,
        requests: Vec<Request>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.server_queue.extend(requests);
        if !self.connecting {
            self.notice = None;
            self.next_connection(win, cx);
        }
    }

    fn next_connection(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.connecting = false;
        cx.notify();
        let Some(mut req) = self.server_queue.pop_front() else {
            return;
        };
        self.connecting = true;
        if req.target == Destination::Active
            && let Some(slot) = self.files.get(&req.anchor)
            && slot.session.is_some()
            && req.replace == Some(slot.pane.entity_id())
        {
            let detail = self.closing_details(&[req.anchor], cx);
            let owner = cx.weak_entity();
            win.open_alert_dialog(cx, move |dialog, _, _| {
                let yes = owner.clone();
                let no = owner.clone();
                let req = req.clone();
                dialog
                    .confirm()
                    .title(label("server_confirm_replace"))
                    .description(detail.clone())
                    .button_props(buttons("login"))
                    .on_cancel(move |_, win, cx| {
                        Self::continue_queue(no.clone(), win, cx);
                        true
                    })
                    .on_ok(move |_, win, cx| {
                        let _ = yes.update(cx, |w, cx| w.start_connection(req.clone(), win, cx));
                        true
                    })
            });
        } else if req.prompt && req.options.agent.is_none() && !req.interactive {
            req.prompt = false;
            let owner = cx.weak_entity();
            let field = cx.new(|cx| InputState::new(win, cx).masked(true));
            let focus = field.clone();
            win.on_next_frame(move |win, cx| focus.update(cx, |f, cx| f.focus(win, cx)));
            win.open_alert_dialog(cx, move |dialog, _, _| {
                let yes = owner.clone();
                let no = owner.clone();
                let field = field.clone();
                let request = req.clone();
                dialog
                    .confirm()
                    .title(req.title())
                    .button_props(buttons("login"))
                    .child(label("password"))
                    .child(Input::new(&field).aria_label(label("password")))
                    .on_cancel(move |_, win, cx| {
                        Self::continue_queue(no.clone(), win, cx);
                        true
                    })
                    .on_ok(move |_, win, cx| {
                        let mut request = request.clone();
                        request.options.password = field.read(cx).value().to_string();
                        let _ = yes.update(cx, |w, cx| w.start_connection(request, win, cx));
                        true
                    })
            });
        } else {
            self.start_connection(req, win, cx);
        }
    }

    fn continue_queue(owner: WeakEntity<Self>, win: &mut Window, cx: &mut App) {
        win.defer(cx, move |win, cx| {
            let _ = owner.update(cx, |w, cx| w.next_connection(win, cx));
        });
    }

    fn start_connection(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        let mut options = request.options.clone();
        if request.interactive {
            let (send, recv) = async_channel::bounded::<itinavis_ssh::Challenge>(1);
            options.challenges = Some(send);
            let host = format!("{}@{}:{}", options.user, options.host, options.port);
            cx.spawn_in(window, async move |owner, cx| {
                while let Ok(challenge) = recv.recv().await {
                    if owner
                        .update_in(cx, |_, win, cx| {
                            let host = host.clone();
                            let challenge = Arc::new(challenge);
                            let fields: Vec<_> = challenge
                                .prompts
                                .iter()
                                .map(|_| cx.new(|cx| InputState::new(win, cx).masked(true)))
                                .collect();
                            let focus = fields.first().cloned();
                            win.open_alert_dialog(cx, move |d, _, _| {
                                let reply = challenge.clone();
                                let inputs = fields.clone();
                                let mut d = d
                                    .confirm()
                                    .title(host.clone())
                                    .button_props(buttons("login"))
                                    .child(challenge.instructions.clone());
                                for (i, (text, field)) in
                                    challenge.prompts.iter().zip(&fields).enumerate()
                                {
                                    d = d.child(text.clone()).child(
                                        Input::new(field)
                                            .id(("ssh-challenge", i))
                                            .aria_label(text.clone()),
                                    );
                                }
                                d.on_ok(move |_, _, cx| {
                                    reply.answer(
                                        inputs
                                            .iter()
                                            .map(|f| f.read(cx).value().to_string())
                                            .collect(),
                                    );
                                    true
                                })
                            });
                            if let Some(field) = focus {
                                win.on_next_frame(move |win, cx| {
                                    field.update(cx, |f, cx| f.focus(win, cx))
                                });
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        let mode = request.prefs.mode.unwrap_or_default();
        let emulation = request.prefs.emulation.unwrap_or_default();
        let storage = request.storage.clone();
        let credentials = request.credentials.clone();
        let via = request.via.clone();
        let job = cx.background_spawn(async move {
            if let Some(storage) = storage {
                let folder = storage.connect(credentials)?;
                return Ok(Opened {
                    connection: None,
                    files: Some(folder),
                    terminal: None,
                });
            }
            Opened::connect(options, mode, emulation, via)
        });
        cx.spawn_in(window, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |w, win, cx| {
                let title = request.title();
                match result {
                    Ok(opened) => {
                        w.install_session(request, opened, win, cx);
                    }
                    Err(ConnectError::UnknownKey(key)) => {
                        let owner = cx.weak_entity();
                        let detail = format!("{}\n{title}\n{key}", label("verify_key"));
                        win.open_alert_dialog(cx, move |dialog, _, _| {
                            let mut retry = request.clone();
                            retry.options.trusted_fingerprint = Some(key.clone());
                            let yes = owner.clone();
                            let no = owner.clone();
                            dialog
                                .confirm()
                                .title(label("unknown_key"))
                                .description(detail.clone())
                                .button_props(buttons("trust"))
                                .on_cancel(move |_, win, cx| {
                                    Self::continue_queue(no.clone(), win, cx);
                                    true
                                })
                                .on_ok(move |_, win, cx| {
                                    let _ = yes.update(cx, |w, cx| {
                                        w.start_connection(retry.clone(), win, cx)
                                    });
                                    true
                                })
                        });
                        return;
                    }
                    Err(e) => {
                        let reason = match e {
                            ConnectError::ChangedKey(key) => {
                                format!("{} · {key}", label("changed_key"))
                            }
                            ConnectError::RevokedKey(key) => {
                                format!("{} · {key}", label("revoked_key"))
                            }
                            ConnectError::Authentication => label("auth_failed"),
                            _ => format!("{} · {e}", label("connection_error")),
                        };
                        let line = format!("{title} · {reason}");
                        w.notice = Some(
                            w.notice
                                .take()
                                .map_or_else(|| line.clone(), |prev| format!("{prev}\n{line}")),
                        );
                    }
                }
                w.next_connection(win, cx);
            });
        })
        .detach();
    }

    fn install_session(
        &mut self,
        req: Request,
        mut opened: Opened,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_preview();
        let title = req.title();
        let anchor = if self.files.contains_key(&req.anchor) {
            req.anchor
        } else {
            self.active
        };
        let bookmarks = match &req.storage {
            Some(storage) => storage.bookmarks(req.profile, cx),
            None => bookmarks::Scope::remote(req.profile, &req.options, cx),
        };
        if req.storage.is_none()
            && let Some(path) = &req.prefs.remote_dir
            && let Some(location) = &mut opened.files
        {
            location.path = path.into();
        }
        let terminal_only = opened.files.is_none();
        let folder = opened
            .files
            .clone()
            .unwrap_or_else(channels::terminal_location);
        let session = Arc::new(Live {
            title,
            profile: req.profile,
            files: opened.files.map(OnceLock::from).unwrap_or_default(),
            connection: opened
                .connection
                .map(|c| Box::new(c) as Box<dyn channels::Channels>),
            prefs: req.prefs,
        });
        let neighbor = self
            .layout
            .neighbor(self.group(anchor))
            .and_then(|id| self.groups.get(&id))
            .map(|g| g.active);
        let id = match req.target {
            Destination::Active
                if anchor == req.anchor
                    && !self.files[&anchor].pinned
                    && !self.locked(anchor, cx)
                    && !self.files[&anchor].pane.read(cx).path_locked()
                    && req.replace == Some(self.files[&anchor].pane.entity_id()) =>
            {
                self.add_files(anchor, folder, win, cx);
                anchor
            }
            Destination::Split | Destination::Neighbor
                if req.target == Destination::Split || neighbor.is_none() =>
            {
                let id = self.split_leaf(anchor, SplitAxis::Columns);
                self.add_files(id, folder, win, cx);
                id
            }
            _ => {
                let from = if req.target == Destination::Neighbor {
                    neighbor.unwrap_or(anchor)
                } else {
                    anchor
                };
                self.create_tab(from, Some(folder), win, cx);
                self.active
            }
        };
        if matches!(req.target, Destination::Neighbor | Destination::Split) {
            self.solo = false;
        }
        self.bind_session(
            id,
            session.clone(),
            bookmarks,
            opened.terminal,
            terminal_only,
            cx,
        );
        if let Some(path) = &session.prefs.local_dir
            && !terminal_only
        {
            let local = self.local.at(path.into());
            if let Some(group) = self.layout.neighbor(self.group(id)) {
                let tab = self.groups[&group].active;
                if self.files[&tab].pane.read(cx).folder().path != local.path
                    || self.files[&tab].pane.read(cx).folder().source.is_remote()
                {
                    self.create_tab(tab, Some(local), win, cx);
                }
            } else {
                let local_id = self.split_leaf(id, SplitAxis::Columns);
                self.add_files(local_id, local, win, cx);
            }
            self.solo = false;
        }
        self.activate(id, cx);
        self.expanded =
            !terminal_only && self.mode == view::WorkMode::Ssh && self.shell().is_some();
        if self.shell().is_some() && self.mode == view::WorkMode::Files {
            self.mode = view::WorkMode::Both;
        }
        if terminal_only || self.expanded {
            self.focus_command(win, cx);
        } else {
            win.focus(&self.focus, cx);
        }
        if let Some(id) = session.profile {
            self.remember_connection(id, cx);
        }
        for request in &mut self.server_queue {
            if request.prompt && request.anchor == anchor {
                request.anchor = id;
            }
        }
        cx.notify();
    }

    fn show_shell_files(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.files[&self.active].terminal_tab {
            self.open_linked_files(self.active, win, cx);
            return;
        }
        if let Some(shell) = self.shell() {
            self.expanded = false;
            self.dismiss_preview();
            if let Some(path) = shell.update(cx, |s, cx| s.follow(self.active, cx)) {
                self.update_pane(cx, |p, cx| p.go_to(path, cx));
            }
            win.focus(&self.focus, cx);
            cx.notify();
        }
    }
    fn toggle_full(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        if self.expanded {
            self.dismiss_operations();
            self.focus_command(win, cx);
        } else {
            win.focus(&self.focus, cx);
        }
        cx.notify();
    }
    pub(super) fn terminal_area(&self, shell: &Entity<Shell>, cx: &Context<Self>) -> AnyElement {
        let title = shell.read(cx).title.clone();
        let expanded = self.expanded;
        div()
            .capture_key_down(cx.listener(|w, e: &KeyDownEvent, win, cx| {
                let key = &e.keystroke;
                if key.modifiers.control && key.modifiers.alt && key.key == "p" {
                    w.local_terminal_dialog(w.active, win, cx);
                    cx.stop_propagation();
                } else if key.modifiers.control && key.modifiers.alt && key.key == "l" {
                    w.environment_dialog(view::Purpose::Startup, win, cx);
                    cx.stop_propagation();
                } else if key.modifiers.control && key.modifiers.shift {
                    match key.key.as_str() {
                        "p" => w.colors_dialog(win, cx),
                        "m" => w.send_dialog(win, cx),
                        "l" => w.environment_dialog(view::Purpose::Current, win, cx),
                        "enter" => w.toggle_full(win, cx),
                        "f" => w.show_shell_files(win, cx),
                        "up" => {
                            w.expanded = false;
                            win.focus(&w.focus, cx);
                            cx.notify();
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .h_9()
                    .px_3()
                    .bg(cx.theme().sidebar)
                    .child(div().min_w_0().flex_1().truncate().text_sm().child(title))
                    .when(!expanded, |d| {
                        d.child(
                            Button::new("shell-colors")
                                .small()
                                .ghost()
                                .label(label("view_colors"))
                                .tooltip("Ctrl+Shift+P")
                                .on_click(cx.listener(|w, _, win, cx| w.colors_dialog(win, cx))),
                        )
                    })
                    .child(
                        Button::new("shell-files")
                            .disabled(!shell.read(cx).has_files())
                            .small()
                            .ghost()
                            .label(label("shell_files"))
                            .tooltip(format!("{}  Ctrl+Shift+F", label("shell_files_hint")))
                            .on_click(cx.listener(|w, _, win, cx| {
                                w.show_shell_files(win, cx);
                            })),
                    )
                    .when(!expanded, |d| {
                        d.child(
                            Button::new("shell-cd")
                                .small()
                                .ghost()
                                .label(label("shell_cd"))
                                .tooltip(label("shell_cd_hint"))
                                .on_click(cx.listener(|w, _, win, cx| {
                                    if let Some(shell) = w.shell() {
                                        let path = w.active_pane(cx).folder().path.clone();
                                        shell.update(cx, |s, cx| s.cd(&path, cx));
                                        win.focus(&shell.read(cx).focus.clone(), cx);
                                    }
                                })),
                        )
                    })
                    .child(
                        Button::new("full")
                            .small()
                            .ghost()
                            .label(label(if expanded { "restore" } else { "maximize" }))
                            .tooltip("Ctrl+Shift+Enter")
                            .on_click(cx.listener(|w, _, win, cx| {
                                w.toggle_full(win, cx);
                            })),
                    ),
            )
            .child(div().flex_1().min_h_0().child(shell.clone()))
            .into_any_element()
    }
}
