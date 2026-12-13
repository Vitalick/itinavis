mod attempt;
mod catalog;
mod sidebar;
pub(crate) use attempt::Attempt;
use itinavis_ssh::{AuthMethod, Stage};
pub(crate) use sidebar::ServerView;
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

/// Only canonical POSIX paths belong in session snapshots. In particular a
/// storage URL or an alternate transport's display string must never be saved.
pub(crate) fn saved_sftp_path(path: &std::path::Path) -> Option<PathBuf> {
    let path = path.to_str()?;
    // PathBuf::join on Windows inserts a backslash for each visited child.
    // Use the same POSIX spelling as the SFTP transport.
    #[cfg(windows)]
    let path = path.replace('\\', "/");
    let prefs = Preferences {
        remote_dir: Some(path.to_owned()),
        ..Default::default()
    };
    (prefs.validate().is_ok() && !path.contains("://") && !path.contains(['?', '#']))
        .then(|| PathBuf::from(path))
}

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
    method: AuthMethod,
    original: catalog::Profile,
    keys: Vec<PathBuf>,
    storage: Option<Storage>,
    credentials: Option<Login>,
    options: Options,
    profile: Option<u64>,
    prefs: Preferences,
    anchor: tabs::TabId,
    replace: Option<EntityId>,
    target: Destination,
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
    diagnostics: Diagnostics,
}

#[derive(Default)]
struct Diagnostics {
    steps: Vec<Stage>,
    unavailable: Option<&'static str>,
    credential: Option<profiles::vault::LoginKey>,
}

impl Live {
    pub(crate) fn has_terminal(&self) -> bool {
        self.connection.is_some()
    }

    fn disconnected(&self) -> bool {
        self.connection.as_ref().is_some_and(|c| c.is_closed())
    }

    fn status(&self) -> String {
        if self.disconnected() {
            format!("○ {}", label("disconnected"))
        } else if let Some(key) = self.diagnostics.unavailable {
            format!("! {}", label(key))
        } else {
            format!("● {}", label("ssh_ready"))
        }
    }

    fn report(&self) -> String {
        self.diagnostics
            .steps
            .iter()
            .copied()
            .map(attempt::stage_name)
            .chain([self.status()])
            .collect::<Vec<_>>()
            .join(" → ")
    }
}

struct Opened {
    connection: Option<Connection>,
    files: Option<Location>,
    terminal: Option<itinavis_ssh::Terminal>,
    diagnostics: Diagnostics,
}

impl Workspace {
    pub(crate) fn review_saved_profile(
        &self,
        tab: PaneId,
        restore: &tabs::Resume,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs::Resume::Server {
            profile,
            files,
            terminal,
            folder,
            ..
        } = restore
        else {
            return;
        };
        let form = Manager::open(self, Some(tab), None, win, cx);
        let mode = match (*files, *terminal) {
            (true, true) => "server_both",
            (_, true) => "server_terminal",
            _ => "server_files",
        };
        let folder = folder.as_deref().and_then(saved_sftp_path);
        form.update(cx, |m, cx| {
            m.load_saved_tab(*profile, mode, folder, win, cx)
        });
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
        let Some(req) = self.server_queue.pop_front() else {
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
        } else {
            self.start_connection(req, win, cx);
        }
    }

    fn continue_queue(owner: WeakEntity<Self>, win: &mut Window, cx: &mut App) {
        win.defer(cx, move |win, cx| {
            let _ = owner.update(cx, |w, cx| w.next_connection(win, cx));
        });
    }

    fn start_connection(&mut self, req: Request, win: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_preview();
        self.expanded = false;
        self.dismiss_servers(win, cx);
        let anchor = if self.files.contains_key(&req.anchor) {
            req.anchor
        } else {
            self.active
        };
        let neighbor = self
            .layout
            .neighbor(self.group(anchor))
            .map(|g| self.groups[&g].active);
        // Keep a replaced tab alive under the login view until authentication
        // succeeds, so cancellation restores the previous connection intact.
        let replace = req.target == Destination::Active
            && anchor == req.anchor
            && (!self.files[&anchor].pinned || self.files[&anchor].resume.is_some())
            && !self.locked(anchor, cx)
            && !self.files[&anchor].pane.read(cx).path_locked()
            && req.replace == Some(self.files[&anchor].pane.entity_id());
        let id = if replace {
            anchor
        } else if req.target == Destination::Split
            || (req.target == Destination::Neighbor && neighbor.is_none())
        {
            self.solo = false;
            let id = self.split_leaf(anchor, SplitAxis::Columns);
            self.add_files(id, channels::terminal_location(), win, cx);
            id
        } else {
            let from = if req.target == Destination::Neighbor {
                self.solo = false;
                neighbor.unwrap_or(anchor)
            } else {
                anchor
            };
            self.create_tab(from, Some(channels::terminal_location()), win, cx);
            self.active
        };
        let owner = cx.weak_entity();
        let attempt = cx.new(|cx| Attempt::new(owner, id, req, replace, win, cx));
        self.files.get_mut(&id).unwrap().attempt = Some(attempt);
        self.activate(id, cx);
        win.focus(&self.focus, cx);
        cx.notify();
        self.connecting = false;
        if !self.server_queue.is_empty() {
            Self::continue_queue(cx.weak_entity(), win, cx);
        }
    }

    // Watch the shared transport once, including sessions with only an SFTP
    // pane. Never hold the last strong reference over an await.
    fn watch_disconnect(&self, session: &Arc<Live>, cx: &mut Context<Self>) {
        if !session.has_terminal() {
            return;
        }
        let session = Arc::downgrade(session);
        let initial = self.settings.transfer.sound_disconnect;
        cx.spawn(async move |owner, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                let Some(live) = session.upgrade() else {
                    return;
                };
                if !live.disconnected() {
                    continue;
                }
                let enabled = owner.update(cx, |w, cx| {
                    cx.notify();
                    let affected = |w: &Workspace| {
                        w.files.values().any(|slot| {
                            slot.belongs_to(&live)
                                && (!slot.terminal_tab
                                    || slot
                                        .shell
                                        .as_ref()
                                        .is_some_and(|s| !s.read(cx).exited_normally()))
                        })
                    };
                    affected(w) && w.settings.transfer.sound_disconnect
                        || Self::other_workspaces(cx).iter().any(|other| {
                            let w = other.read(cx);
                            affected(w) && w.settings.transfer.sound_disconnect
                        })
                });
                // A tab may have moved to another window and outlived its opener.
                transfer::signal(enabled.unwrap_or(initial));
                return;
            }
        })
        .detach();
    }

    fn install_session(
        &mut self,
        id: PaneId,
        req: Request,
        mut opened: Opened,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.active == id;
        let title = req.title();
        if let Some(error) = opened.diagnostics.unavailable {
            self.notice = Some(format!("{} · {}", title, label(error)));
        }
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
            diagnostics: opened.diagnostics,
        });
        let restored = self.files[&id]
            .resume
            .is_some()
            .then(|| (self.files[&id].title.clone(), self.files[&id].pinned));
        self.add_files(id, folder, win, cx);
        if let Some((title, pinned)) = restored
            && let Some(slot) = self.files.get_mut(&id)
        {
            slot.title = title;
            slot.pinned = pinned;
        }
        self.bind_session(
            id,
            session.clone(),
            bookmarks,
            opened.terminal,
            terminal_only,
            cx,
        );
        if active
            && let Some(path) = &session.prefs.local_dir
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
        if active {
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
        }
        if let Some(id) = session.profile {
            self.remember_connection(id, cx);
        }
        if session.disconnected() {
            transfer::signal(self.settings.transfer.sound_disconnect);
        } else {
            transfer::signal(if session.diagnostics.unavailable.is_some() {
                self.settings.transfer.sound_disconnect
            } else {
                self.settings.transfer.sound_connected
            });
            self.watch_disconnect(&session, cx);
        }
        cx.notify();
    }

    fn show_shell_files(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.open_linked_files(self.active, win, cx);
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
