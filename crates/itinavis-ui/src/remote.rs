mod access;
pub(crate) use access::PasswordEntry;
mod attempt;
mod availability;
mod catalog;
mod key_picker;
mod key_tools;
pub(crate) use key_tools::KeyTool;
mod public_key_assistant;
mod quick_connect;
pub(crate) use key_picker::pick_for_input as pick_ssh_key;
pub(crate) use quick_connect::PendingQuickConnect;

pub(crate) fn validate_ssh_defaults(user: &str, key: &str) -> Result<(), &'static str> {
    if !user.is_empty() && !catalog::valid_name(user) {
        return Err("ssh.profile.invalid_user");
    }
    if key.contains("PRIVATE KEY-----") || user.contains("PRIVATE KEY-----") {
        return Err("server.key_error");
    }
    if !key.is_empty() {
        key_picker::validate(key.into())?;
    }
    Ok(())
}
mod sidebar;
mod sudo;
pub(crate) use attempt::Attempt;
use itinavis_ssh::{AuthMethod, Stage};
pub(crate) use sidebar::ServerView;
pub(crate) use sidebar::plugins::PluginSection;
pub(super) mod channels;
mod profiles;
pub(crate) use profiles::vault::SettingsFileProtection;
mod storage;
use storage::{Login, Storage};

use super::*;
use availability::SshChannels;
use catalog::{FileView, Mode, Preferences};
use commands::buttons;
use itinavis_plugins::{Plugin, enabled};
use itinavis_ssh::{ConnectError, Connection, Options};
use itinavis_terminal::Emulation;
use std::sync::OnceLock;

pub(super) use profiles::{
    Manager, ServerBackup, ServerImport, ServerStore,
    keyring::{KeyBackup, KeyImport},
};

/// SSH also serves file-only connections, even without the terminal core.
pub(crate) fn ssh_terminal_available(has: impl Fn(Plugin) -> bool) -> bool {
    has(Plugin::Terminal) && has(Plugin::Ssh)
}

/// Only canonical POSIX paths belong in session snapshots. In particular a
/// storage URL or an alternate transport's display string must never be saved.
pub(crate) fn saved_sftp_path(path: &std::path::Path) -> Option<PathBuf> {
    // PathBuf::join on Windows inserts a backslash for each visited child.
    // Use the same POSIX spelling as the SFTP transport.
    let path = path.to_str()?.replace(std::path::MAIN_SEPARATOR, "/");
    let prefs = Preferences {
        remote_dir: Some(path.to_owned()),
        ..Default::default()
    };
    (prefs.validate().is_ok() && !path.contains("://") && !path.contains(['?', '#']))
        .then(|| PathBuf::from(path))
}

#[derive(Clone)]
pub(crate) struct ProfileLabel {
    pub name: String,
    pub storage: Option<&'static str>,
    pub storage_plugin: Option<String>,
}

pub(crate) fn profile_labels(
    path: &std::path::Path,
) -> std::io::Result<BTreeMap<u64, ProfileLabel>> {
    Ok(catalog::load(path)?
        .profiles
        .into_iter()
        .map(|p| {
            (
                p.id,
                ProfileLabel {
                    name: p.name,
                    storage: p.storage.as_ref().map(Storage::protocol),
                    storage_plugin: p.storage.as_ref().map(|storage| {
                        match storage {
                            Storage::Unavailable(raw) => raw.get("type").and_then(|v| v.as_str()),
                            _ => storage.plugin().map(Plugin::id),
                        }
                        .unwrap_or("storage")
                        .to_owned()
                    }),
                },
            )
        })
        .collect())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Destination {
    Active,
    Tab,
    Neighbor,
    Split(SplitAxis),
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
    /// Only direct Quick connect submissions defer their tab until DNS succeeds.
    quick_connect: Option<EntityId>,
    /// Insert after the preceding connection in the same multi-launch.
    follow_previous: bool,
    replace: Option<EntityId>,
    /// Only the original disconnected tab may receive this request.
    restored: bool,
    target: Destination,
}

impl Request {
    fn tab_name(&self) -> String {
        if self.original.name.trim().is_empty() {
            self.title()
        } else {
            self.original.name.clone()
        }
    }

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
    /// Connection name captured at sign-in, independent of the endpoint and any tab alias.
    pub name: String,
    pub title: String,
    pub profile: Option<u64>,
    pub files: OnceLock<Location>,
    connection: Option<Box<dyn channels::Channels>>,
    prefs: Preferences,
    diagnostics: Diagnostics,
}

#[derive(Default)]
struct Diagnostics {
    // One-off connections have no catalog record. This contains the endpoint
    // and key choices only, never the active connection or password.
    quick_profile: Option<Box<catalog::Profile>>,
    storage: Option<&'static str>,
    storage_plugin: Option<Plugin>,
    root_login: bool,
    steps: Vec<Stage>,
    unavailable: Option<&'static str>,
    credential: Option<profiles::vault::LoginKey>,
}

impl Live {
    pub(crate) fn tab_plugin(&self, files: bool) -> Option<Plugin> {
        self.diagnostics.storage_plugin.or_else(|| {
            self.has_ssh_transport()
                .then_some(if files { Plugin::Sftp } else { Plugin::Ssh })
        })
    }

    pub(crate) fn storage_protocol(&self) -> Option<&'static str> {
        self.diagnostics.storage
    }

    pub(crate) fn has_ssh_transport(&self) -> bool {
        self.connection.is_some()
    }

    pub(crate) fn has_terminal(&self) -> bool {
        self.has_ssh_transport() && ssh_terminal_available(enabled)
    }

    pub(crate) fn disconnected(&self) -> bool {
        self.connection.as_ref().is_some_and(|c| c.is_closed())
    }

    fn status(&self, pane: &FilePane) -> String {
        if self.disconnected() {
            format!("○ {}", label("tabs.status.connection_lost"))
        } else if self.storage_protocol().is_some() {
            let (symbol, key) = match pane.listing_status() {
                itinavis_files_ui::ListingStatus::Pending => ("…", "tabs.status.loading_folder"),
                itinavis_files_ui::ListingStatus::Ready => ("●", "tabs.status.folder_loaded"),
                itinavis_files_ui::ListingStatus::Failed => ("!", "tabs.status.folder_failed"),
            };
            format!("{symbol} {}", label(key))
        } else if let Some(key) = self.diagnostics.unavailable {
            format!("! {}", label(key))
        } else {
            format!("● {}", label("ssh.status.ready"))
        }
    }

    fn report(&self, status: &str) -> String {
        self.diagnostics
            .steps
            .iter()
            .copied()
            .map(attempt::stage_name)
            .chain([status.to_owned()])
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

pub(crate) fn saved_mode_key(files: bool, terminal: bool) -> &'static str {
    match (files, terminal) {
        (true, true) => "server.layout.both",
        (_, true) => "server.layout.terminal",
        _ => "server.layout.files",
    }
}

impl Workspace {
    pub(crate) fn review_saved_profile(
        &self,
        tab: PaneId,
        restore: &tabs::Resume,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if restore.blocker().is_some() {
            return;
        }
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
        let mode = saved_mode_key(*files, *terminal);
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

    pub(super) fn choose_server_at(
        &self,
        id: tabs::TabId,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let manager = Manager::open(self, Some(id), None, win, cx);
        if let Some(axis) = split {
            manager.update(cx, |m, cx| m.set_split(axis, win, cx));
        }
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
        // A storage password dialog or a previous request can outlive a tab.
        // Never apply its credentials to a replacement or fall back to a new tab.
        let req = loop {
            let Some(mut req) = self.server_queue.pop_front() else {
                return;
            };
            if req.restored && !self.restored_target_exists(&req, cx) {
                continue;
            }
            if let Err(key) = req.prepare_plugins() {
                if let Some(id) = req.quick_connect {
                    self.finish_quick_connect(id, Some(key), win, cx);
                } else {
                    self.notice = Some(label(key));
                }
                continue;
            }
            if let Some(id) = req.quick_connect {
                self.resolve_quick_connect(id, req, win, cx);
                continue;
            }
            break req;
        };
        self.connecting = true;
        if req.target == Destination::Active
            && let Some(slot) = self.files.get(&req.anchor)
            && slot.session.is_some()
            && !slot.connection_lost(cx)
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
                    .title(label("server.edit.confirm_replace"))
                    .description(detail.clone())
                    .footer(buttons("ssh.login"))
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

    fn restored_target_exists(&self, req: &Request, cx: &App) -> bool {
        self.files.get(&req.anchor).is_some_and(|slot| {
            req.replace == Some(slot.pane.entity_id())
                && slot.attempt.is_none()
                && !slot.pane.read(cx).path_locked()
                && !self.locked(req.anchor, cx)
                && match &slot.session {
                    Some(live) => {
                        live.profile == req.profile
                            && slot.connection_lost(cx)
                            && (live.profile.is_some() || live.diagnostics.quick_profile.is_some())
                    }
                    None => matches!(&slot.resume,
                        Some(tabs::Resume::Server {profile:Some(id),..}) if Some(*id)==req.profile
                    ),
                }
        })
    }

    fn continue_queue(owner: WeakEntity<Self>, win: &mut Window, cx: &mut App) {
        win.defer(cx, move |win, cx| {
            let _ = owner.update(cx, |w, cx| w.next_connection(win, cx));
        });
    }

    fn start_connection(&mut self, req: Request, win: &mut Window, cx: &mut Context<Self>) {
        let (id, replace) = self.connection_tab(&req, win, cx);
        let owner = cx.weak_entity();
        if let Some(next) = self.server_queue.front_mut().filter(|r| r.follow_previous) {
            next.anchor = id;
        }
        let attempt = cx.new(|cx| Attempt::new(owner, id, req, replace, win, cx));
        self.attach_attempt(id, attempt, win, cx);
        self.connecting = false;
        if !self.server_queue.is_empty() {
            Self::continue_queue(cx.weak_entity(), win, cx);
        }
    }

    fn connection_tab(
        &mut self,
        req: &Request,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> (PaneId, bool) {
        self.dismiss_preview();
        self.expanded = false;
        self.dismiss_servers(win, cx);
        let first = self.files.is_empty();
        if first {
            self.first_tab(channels::terminal_location(), win, cx);
        }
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
            && (!self.files[&anchor].pinned
                || self.files[&anchor].resume.is_some()
                || req.restored)
            && !self.locked(anchor, cx)
            && !self.files[&anchor].pane.read(cx).path_locked()
            && req.replace == Some(self.files[&anchor].pane.entity_id());
        let id = if first || replace {
            anchor
        } else if matches!(req.target, Destination::Split(_))
            || (req.target == Destination::Neighbor && neighbor.is_none())
        {
            self.solo = false;
            self.expanded = false;
            let axis = match req.target {
                Destination::Split(axis) => axis,
                _ => SplitAxis::Columns,
            };
            let id = self.split_leaf(anchor, axis);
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
        (id, replace)
    }

    fn attach_attempt(
        &mut self,
        id: PaneId,
        attempt: Entity<Attempt>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.files.get_mut(&id).unwrap().attempt = Some(attempt);
        self.activate(id, cx);
        win.focus(&self.focus, cx);
        cx.notify();
    }

    // Watch the shared transport once, including sessions with only an SFTP
    // pane. Never hold the last strong reference over an await.
    fn watch_disconnect(&self, session: &Arc<Live>, cx: &mut Context<Self>) {
        if !session.has_ssh_transport() {
            return;
        }
        let session = Arc::downgrade(session);
        cx.spawn(async move |_, cx| {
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
                // Tabs can outlive the window that created the connection.
                // Refresh all affected strips, but make at most one sound.
                let enabled = cx.update(|cx| {
                    let mut enabled = false;
                    let mut sources = Vec::new();
                    for target in Self::workspaces(cx).collect::<Vec<_>>() {
                        let w = target.read(cx);
                        let mut refresh = false;
                        for slot in w.files.values().filter(|s| s.belongs_to(&live)) {
                            refresh = true;
                            if !slot.terminal_tab {
                                sources.push(slot.pane.clone());
                            }
                            enabled |= w.settings.transfer.sound_disconnect
                                && (!slot.terminal_tab
                                    || slot
                                        .shell
                                        .as_ref()
                                        .is_some_and(|s| !s.read(cx).exited_normally()));
                        }
                        if refresh {
                            cx.notify(target.entity_id());
                        }
                    }
                    for pane in sources {
                        pane.update(cx, FilePane::disconnect_searches);
                    }
                    enabled
                });
                transfer::signal(enabled);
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
        let previous = if req.restored
            && let Some(shell) = &self.files[&id].shell
        {
            shell.update(cx, |s, cx| s.before_ssh_reconnect(cx))
        } else {
            None
        };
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
        // Use the effective SSH login after any retry, never a profile title
        // or a host name that happens to contain "root".
        if req.profile.is_none() && opened.connection.is_some() && req.via.is_none() {
            let mut profile = req.original.clone();
            profile.id = 0;
            profile.user.clone_from(&req.options.user);
            opened.diagnostics.quick_profile = Some(Box::new(profile));
        }
        opened.diagnostics.root_login = opened.connection.is_some() && req.options.user == "root";
        opened.diagnostics.storage = req.storage.as_ref().map(Storage::protocol);
        opened.diagnostics.storage_plugin = req.storage.as_ref().and_then(Storage::plugin);
        let session = Arc::new(Live {
            name: req.tab_name(),
            title,
            profile: req.profile,
            files: opened.files.map(OnceLock::from).unwrap_or_default(),
            connection: opened
                .connection
                .map(|c| Box::new(c) as Box<dyn channels::Channels>),
            prefs: req.prefs,
            diagnostics: opened.diagnostics,
        });
        let file_view = (!terminal_only
            && (req.restored
                || matches!(
                    self.files[&id].resume,
                    Some(tabs::Resume::Server { files: true, .. })
                )))
        .then(|| tabs::FileTabView::capture(self.files[&id].pane.read(cx)));
        let restored = (req.restored || self.files[&id].resume.is_some())
            .then(|| (self.files[&id].title.clone(), self.files[&id].pinned));
        self.add_files(id, folder, win, cx);
        if let Some((title, pinned)) = restored
            && let Some(slot) = self.files.get_mut(&id)
        {
            slot.title = title;
            slot.pinned = pinned;
        }
        let pair = !terminal_only && opened.terminal.is_some();
        let focus = self.install_channels(id, session.clone(), bookmarks, opened.terminal, win, cx);
        if let Some(previous) = previous
            && let Some(shell) = &self.files[&focus].shell
        {
            shell.update(cx, |s, _| s.restore_ssh_output(&previous));
        }
        if let Some(view) = file_view {
            self.files[&id].pane.update(cx, |p, cx| view.apply(p, cx));
        }
        if active
            && let Some(path) = &session.prefs.local_dir
            && !terminal_only
            && !pair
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
            if pair {
                self.solo = false;
            }
            self.select_tab(focus, win, cx);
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

    fn toggle_full(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        if self.expanded {
            self.dismiss_operations();
        }
        self.focus_command(win, cx);
        cx.notify();
    }
}
