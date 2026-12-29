use super::*;
use crate::controls::Checkbox;
use crate::sidebar_tree::TreeOrder;
use catalog::{Catalog, Profile};
use gpui_kit::component::{
    IndexPath,
    dialog::DialogId,
    select::{SelectEvent, SelectItem, SelectState},
};
use itinavis_terminal::Scheme;
use std::collections::BTreeSet;

mod appearance;
mod editor;
pub(super) mod keyring;
mod launch;
mod legacy;
mod network;
mod portability;
pub(crate) use portability::{ServerBackup, ServerImport};
mod quick;
mod rclone_picker;
mod s3_picker;
mod selection;
mod storage_form;
#[cfg(test)]
mod tests;
mod tree;
pub(super) mod vault;

pub(super) fn system_user() -> String {
    std::env::var("USERNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("USER").ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.contains(char::is_control))
        .unwrap_or_default()
}

/// One catalogue and selection per workspace window, independent of the lifetime
/// of the editor and sidebar. The editor's uncommitted fields stay private.
#[derive(Default)]
pub(crate) struct ServerStore(std::cell::OnceCell<Entity<Store>>);

impl ServerStore {
    fn get(&self, cx: &mut App) -> Entity<Store> {
        self.0
            .get_or_init(|| Store::open(settings::config_file("ssh-profiles.json"), cx))
            .clone()
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TreeState {
    #[serde(default)]
    show_details: bool,
    expanded: BTreeSet<String>,
    alphabetic: bool,
    #[serde(default)]
    order: Option<TreeOrder>,
    #[serde(default)]
    manual: Vec<selection::Target>,
    #[serde(default)]
    hide_transfers: bool,
}

// Previous releases stored only the list of open folders.
#[derive(Default, serde::Deserialize)]
#[serde(untagged)]
enum StoredTree {
    State(TreeState),
    Folders(BTreeSet<String>),
    #[default]
    Empty,
}

pub(super) struct Store {
    show_details: bool,
    show_checks: bool,
    order: TreeOrder,
    manual: BTreeMap<selection::Target, usize>,
    show_transfers: bool,
    can_undo_import: bool,
    // The tree cursor anchors range selections. It never supplies an editor's save target.
    cursor: Option<u64>,
    group_cursor: Option<String>,
    checked: BTreeSet<u64>,
    checked_groups: BTreeSet<String>,
    expanded: BTreeSet<String>,
    revision: Arc<std::sync::Mutex<u64>>,
    sequence: u64,
    path: Option<PathBuf>,
    data: Catalog,
    busy: bool,
    error: Option<&'static str>,
}

impl Store {
    fn replace_data(&mut self, data: Catalog, cx: &mut Context<Self>) {
        let valid: BTreeSet<_> = data.profiles.iter().map(|p| p.id).collect();
        self.cursor = self.cursor.filter(|id| valid.contains(id));
        self.checked.retain(|id| valid.contains(id));
        let previous = self.expanded.clone();
        let manual_len = self.manual.len();
        let mut renamed = false;
        // Renaming a folder keeps its catalogue slot. A deletion never transfers
        // an expansion to the unrelated folder which slides into that slot.
        if data.groups.len() >= self.data.groups.len() {
            for (old, new) in self.data.groups.iter().zip(&data.groups) {
                if old != new && !data.groups.contains(old) && !self.data.groups.contains(new) {
                    if previous.contains(old) {
                        self.expanded.insert(new.clone());
                    }
                    if self.checked_groups.remove(old) {
                        self.checked_groups.insert(new.clone());
                    }
                    if self.group_cursor.as_ref() == Some(old) {
                        self.group_cursor = Some(new.clone());
                    }
                    if let Some(ix) = self.manual.remove(&selection::Target::Group(old.clone())) {
                        self.manual
                            .insert(selection::Target::Group(new.clone()), ix);
                        renamed = true;
                    }
                }
            }
        }
        self.group_cursor = self.group_cursor.take().filter(|g| data.groups.contains(g));
        self.manual.retain(|key, _| match key {
            selection::Target::Profile(id) => valid.contains(id),
            selection::Target::Group(path) => data.groups.contains(path),
            _ => false,
        });
        self.expanded.retain(|path| data.groups.contains(path));
        self.data = data;
        self.prune_marks();
        if previous != self.expanded || manual_len != self.manual.len() || renamed {
            self.save_tree(cx);
        }
    }

    fn save_tree(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.as_ref().map(|p| p.with_extension("tree.json")) else {
            return;
        };
        self.sequence += 1;
        let sequence = self.sequence;
        let revision = self.revision.clone();
        let mut manual: Vec<_> = self.manual.keys().cloned().collect();
        manual.sort_by_key(|t| self.manual[t]);
        let view = TreeState {
            show_details: self.show_details,
            expanded: self.expanded.clone(),
            alphabetic: self.order == TreeOrder::Alphabetic,
            order: Some(self.order),
            manual,
            hide_transfers: !self.show_transfers,
        };
        let write = cx.background_spawn(async move {
            let mut last = revision.lock().unwrap_or_else(|e| e.into_inner());
            if *last >= sequence {
                return Ok(());
            }
            *last = sequence;
            settings::write_json(&path, &view)
        });
        cx.spawn(async move |store, cx| {
            if write.await.is_err() {
                let _ = store.update(cx, |v, cx| {
                    if v.sequence == sequence {
                        v.error = Some("ssh.profile.write_error");
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn open(path: std::io::Result<PathBuf>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let job = cx.background_spawn(async move {
                path.and_then(|path| {
                    let data = catalog::load(&path)?;
                    let mut view = match settings::read_json(&path.with_extension("tree.json")) {
                        Ok(StoredTree::State(view)) => view,
                        legacy => TreeState {
                            show_details: false,
                            expanded: match legacy {
                                Ok(StoredTree::Folders(groups)) => groups,
                                _ => BTreeSet::new(),
                            },
                            alphabetic: data.alphabetic,
                            ..Default::default()
                        },
                    };
                    view.expanded.retain(|group| data.groups.contains(group));
                    let can_undo = catalog::before_import(&path, &data).is_ok();
                    Ok((path, data, view, can_undo))
                })
            });
            cx.spawn(async move |store: WeakEntity<Self>, cx| {
                let result = job.await;
                let _ = store.update(cx, |store, cx| {
                    store.busy = false;
                    match result {
                        Ok((path, data, view, can_undo)) => {
                            store.can_undo_import = can_undo;
                            store.expanded = view.expanded;
                            store.order = view.order.unwrap_or(if view.alphabetic {
                                TreeOrder::Alphabetic
                            } else {
                                TreeOrder::Manual
                            });
                            store.set_manual_order(view.manual);
                            store.show_transfers = !view.hide_transfers;
                            store.show_details = view.show_details;
                            store.path = Some(path);
                            store.data = data;
                        }
                        Err(_) => store.error = Some("ssh.profile.read_error"),
                    }
                    cx.notify();
                });
            })
            .detach();
            Self {
                cursor: None,
                group_cursor: None,
                checked: BTreeSet::new(),
                checked_groups: BTreeSet::new(),
                expanded: BTreeSet::new(),
                order: TreeOrder::Manual,
                manual: BTreeMap::new(),
                show_transfers: true,
                show_details: false,
                show_checks: false,
                can_undo_import: false,
                sequence: 0,
                revision: Default::default(),
                path: None,
                data: Catalog::default(),
                busy: true,
                error: None,
            }
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Favorites,
    Recent,
    Live,
}

enum CatalogChange {
    Save,
    Move(Vec<selection::Target>, String),
    Import,
    Batch(BTreeSet<u64>),
    Palette,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Summary,
    Credentials,
    Account,
    Options,
    Defaults,
    Batch,
}

// Authentication and palette values also occur in saved profiles.
fn option_label(value: &str) -> String {
    label(match value {
        "ssh_only_name" => "ssh.authentication.only_name",
        "ssh_only_key" => "ssh.authentication.only_key",
        "ssh_only_password" => "ssh.authentication.only_password",
        "ssh_public_auto" => "ssh.authentication.public_auto",
        "ssh_prompts_auto" => "ssh.authentication.prompts_auto",
        "ssh_password_key" => "ssh.authentication.password_key",
        "ssh_pageant" => "ssh.authentication.pageant",
        "ssh_agent" => "ssh.authentication.agent",
        "ssh_interactive" => "ssh.authentication.interactive",
        other => Scheme::ALL
            .into_iter()
            .find(|s| s.key() == other)
            .map(crate::terminal::scheme_label)
            .unwrap_or(other),
    })
}

#[derive(Clone)]
struct Choice(&'static str);

impl SelectItem for Choice {
    type Value = &'static str;
    fn value(&self) -> &Self::Value {
        &self.0
    }
    fn title(&self) -> SharedString {
        if self.0 == "storage.ssh" {
            let channels = SshChannels::current();
            if !channels.both()
                && let Some(mode) = channels.resolve(None)
            {
                return mode.short_label().into();
            }
        }
        if Emulation::ALL.iter().any(|e| e.term() == self.0) {
            return self.0.into();
        }
        option_label(self.0).into()
    }
}

type Picker = Entity<SelectState<Vec<Choice>>>;
type Field = Entity<InputState>;

pub(crate) struct Manager {
    storage: storage_form::StorageForm,
    owner: WeakEntity<Workspace>,
    store: Entity<Store>,
    anchor: tabs::TabId,
    sidebar: bool,
    pending_import: Option<legacy::Source>,
    dialog_id: Option<DialogId>,
    chooser_id: Option<DialogId>,
    filter: Filter,
    page: Page,
    search: Field,
    collapsed_search_groups: BTreeSet<String>,
    server_context: tree::ServerContext,
    tree_focus: FocusHandle,
    selected: Option<u64>,
    name: Field,
    description: Field,
    host: Field,
    user: Field,
    port: Field,
    key: Field,
    managed_key_name: Option<(String, String)>,
    batch_folder: Option<String>,
    batch_key_names: BTreeMap<PathBuf, String>,
    password: Field,
    group: Field,
    local: Field,
    remote: Field,
    scheme: Picker,
    appearance: appearance::ProfileAppearanceForm,
    emulation: Picker,
    cols: Field,
    rows: Field,
    scrollback: Field,
    keepalive: Field,
    timeout: Field,
    forwards: Vec<network::Forward>,
    view: Picker,
    mode: Picker,
    double_click: Option<Mode>,
    target: Picker,
    favorite: bool,
    authentication: Picker,
    unlocked: Option<String>,
    jump: Option<std::sync::Weak<Live>>,
    changes: BTreeSet<&'static str>,
    error: Option<&'static str>,
}

impl Manager {
    fn tree_cursor(&self, cx: &App) -> Option<u64> {
        self.selected.or(self.store.read(cx).cursor)
    }

    fn point_to(&mut self, id: u64, cx: &mut Context<Self>) {
        self.selected = Some(id);
        if self.store.read(cx).cursor != Some(id) {
            self.store.update(cx, |store, cx| {
                store.cursor = Some(id);
                store.group_cursor = None;
                cx.notify();
            });
        }
    }

    fn check(&self, cx: &mut Context<Self>, apply: impl FnOnce(&mut BTreeSet<u64>)) {
        self.store.update(cx, |store, cx| {
            apply(&mut store.checked);
            store.prune_marks();
            store.clear_empty_cursor();
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn open(
        w: &Workspace,
        tab: Option<tabs::TabId>,
        selected: Option<u64>,
        win: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let store = w
            .servers
            .as_ref()
            .map(|m| m.read(cx).store.clone())
            .unwrap_or_else(|| w.server_store.get(cx));
        Self::dialog(
            store,
            tab.unwrap_or(w.active),
            Page::Summary,
            selected,
            win,
            cx,
        )
    }

    fn dialog(
        store: Entity<Store>,
        anchor: tabs::TabId,
        page: Page,
        selected: Option<u64>,
        win: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let owner = cx.weak_entity();
        let form = cx.new(|cx| Self::new(owner, store, anchor, false, win, cx));
        form.update(cx, |m, cx| {
            if selected.is_some() {
                m.choose(selected, win, cx);
            }
            if page == Page::Defaults {
                let defaults = m.store.read(cx).data.defaults.clone();
                m.set_prefs(&defaults, win, cx);
            }
            if page == Page::Batch
                && m.store
                    .read(cx)
                    .data
                    .profiles
                    .iter()
                    .any(|p| p.private_key.starts_with(itinavis_ssh::MANAGED_PREFIX))
            {
                let job = cx.background_spawn(async { keyring::choices() });
                cx.spawn(async move |owner, cx| {
                    if let Ok(names) = job.await {
                        let _ = owner.update(cx, |m, _| {
                            m.batch_key_names = names.into_iter().collect();
                        });
                    }
                })
                .detach();
            }
            m.page = page;
        });
        let content = form.clone();
        let id = win.open_dialog(cx, move |dialog, win, cx| {
            let m = content.read(cx);
            if m.appearance.editor.is_some() {
                let owner = content.downgrade();
                return dialog
                    .title(label("terminal.design.title"))
                    .centered()
                    .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 60.))
                    .overlay_closable(false)
                    .on_cancel(move |_, win, cx| {
                        let _ = owner.update(cx, |m, cx| m.finish_design(false, win, cx));
                        false
                    })
                    .child(content.clone());
            }
            let title = match m.page {
                Page::Summary => "ssh.sidebar.servers",
                Page::Batch if m.batch_folder.is_some() => "server.folder.edit",
                Page::Batch => "server.catalog.batch_title",
                Page::Defaults => "server.catalog.default_settings",
                _ if m.selected.is_some() => "ssh.prompt.edit",
                _ => "ssh.profile.new",
            };
            let width = if m.page == Page::Summary { 33. } else { 46. };
            let mut top = (win.viewport_size().height * 0.055).min(px(52.));
            if cx.platform_info().is_mac() {
                top = top.max(gpui_kit::component::TITLE_BAR_HEIGHT + win.rem_size() / 2.);
            }
            dialog
                .title(label(title))
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * width))
                .margin_top(top)
                .overlay_closable(m.page == Page::Summary)
                .child(content.clone())
        });
        form.update(cx, |m, _| m.dialog_id = Some(id));
        let weak = form.downgrade();
        win.on_next_frame(move |win, cx| {
            let _ = weak.update(cx, |m, cx| {
                let field = match m.page {
                    Page::Summary => &m.search,
                    Page::Defaults => &m.local,
                    _ if m.storage.settings(cx).is_some() => &m.storage.bucket,
                    _ if m.selected.is_some() => &m.name,
                    _ => &m.host,
                };
                field.update(cx, |f, cx| f.focus(win, cx));
            });
        });
        form
    }

    fn connect_form(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(request) = self.connection(cx) else {
            return;
        };
        let owner = self.owner.clone();
        let store = self.store.clone();
        self.close_form(win, cx);
        if let Some(id) = self.chooser_id.take() {
            win.close_dialog_by_id(id, cx);
        }
        win.defer(cx, move |win, cx| {
            Self::queue_profiles(owner, store, vec![request], win, cx)
        });
    }

    fn close_form(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.lock_fields(win, cx);
        if let Some(id) = self.dialog_id.take() {
            win.close_dialog_by_id(id, cx);
        }
    }

    pub(super) fn edit_request(
        &mut self,
        req: &Request,
        mode: Mode,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.page = Page::Account;
        let key = match mode {
            Mode::Files => "server.layout.files",
            Mode::Terminal => "server.layout.terminal",
            Mode::Both => "server.layout.both",
        };
        if req.profile.is_some() {
            self.load_saved_tab(
                req.profile,
                key,
                req.prefs.remote_dir.as_ref().map(PathBuf::from),
                win,
                cx,
            );
        } else {
            for (field, value) in [
                (&self.host, req.options.host.clone()),
                (&self.user, req.options.user.clone()),
                (&self.port, req.options.port.to_string()),
                (&self.name, req.original.name.clone()),
                (&self.key, req.original.private_key.clone()),
            ] {
                field.update(cx, |field, cx| field.set_value(value, win, cx));
            }
            self.resolve_key_name(cx);
            self.storage.select(req.storage.as_ref(), win, cx);
            self.set_prefs(&req.prefs, win, cx);
            self.target.update(cx, |field, cx| {
                field.set_selected_value(&"server.catalog.active", win, cx)
            });
        }
    }

    pub(super) fn load_saved_tab(
        &mut self,
        profile: Option<u64>,
        mode: &'static str,
        folder: Option<PathBuf>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.page = Page::Account;
        let apply = move |m: &mut Self, win: &mut Window, cx: &mut Context<Self>| {
            m.choose(profile, win, cx);
            if let Some(folder) = &folder
                && m.selected.is_some()
                && m.storage.settings(cx).is_none()
            {
                m.remote.update(cx, |field, cx| {
                    field.set_value(folder.to_string_lossy().to_string(), win, cx)
                });
            }
            m.target.update(cx, |field, cx| {
                field.set_selected_value(&"server.catalog.active", win, cx)
            });
            m.mode
                .update(cx, |field, cx| field.set_selected_value(&mode, win, cx));
            cx.notify();
        };
        if self.store.read(cx).busy {
            let mut once = Some(apply);
            cx.observe_in(&self.store, win, move |m, store, win, cx| {
                if !store.read(cx).busy
                    && let Some(apply) = once.take()
                {
                    apply(m, win, cx);
                }
            })
            .detach();
        } else {
            apply(self, win, cx);
        }
    }

    pub(super) fn sidebar(
        w: &Workspace,
        store: Option<Entity<Store>>,
        win: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let store = store.unwrap_or_else(|| w.server_store.get(cx));
        let owner = cx.weak_entity();
        cx.new(|cx| Self::new(owner, store, w.active, true, win, cx))
    }

    fn new(
        owner: WeakEntity<Workspace>,
        store: Entity<Store>,
        anchor: tabs::TabId,
        sidebar: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field =
            |cx: &mut Context<Self>, win: &mut Window| cx.new(|cx| InputState::new(win, cx));
        let picker = |keys: Vec<_>, cx: &mut Context<Self>, win: &mut Window| {
            cx.new(|cx| {
                SelectState::new(
                    keys.into_iter().map(Choice).collect::<Vec<_>>(),
                    Some(IndexPath::new(0)),
                    win,
                    cx,
                )
            })
        };
        let mut schemes = vec!["server.inherit"];
        schemes.extend(Scheme::ALL.map(|s| s.key()));
        let mut emulations = vec!["server.inherit"];
        emulations.extend(Emulation::ALL.map(Emulation::term));
        let selected = if sidebar { store.read(cx).cursor } else { None };
        let manager = Self {
            storage: storage_form::StorageForm::new(win, cx),
            owner,
            store,
            anchor,
            sidebar,
            pending_import: None,
            dialog_id: None,
            chooser_id: None,
            filter: Filter::All,
            page: if sidebar {
                Page::Summary
            } else {
                Page::Account
            },
            collapsed_search_groups: BTreeSet::new(),
            server_context: Default::default(),
            tree_focus: cx.focus_handle(),
            search: cx
                .new(|cx| InputState::new(win, cx).placeholder(label("server.catalog.search"))),
            selected,
            name: cx.new(|cx| InputState::new(win, cx).placeholder(label("ssh.profile.quick"))),
            description: field(cx, win),
            host: field(cx, win),
            user: cx.new(|cx| InputState::new(win, cx).placeholder(system_user())),
            key: cx.new(|cx| {
                InputState::new(win, cx).placeholder(label("ssh.credentials.key_placeholder"))
            }),
            managed_key_name: None,
            batch_folder: None,
            batch_key_names: BTreeMap::new(),
            port: cx.new(|cx| InputState::new(win, cx).default_value("22")),
            password: cx.new(|cx| InputState::new(win, cx).masked(true)),
            group: cx
                .new(|cx| InputState::new(win, cx).placeholder(label("server.groups.ungrouped"))),
            local: field(cx, win),
            remote: field(cx, win),
            scheme: picker(schemes, cx, win),
            appearance: appearance::ProfileAppearanceForm::new(win, cx),
            emulation: picker(emulations, cx, win),
            cols: field(cx, win),
            rows: field(cx, win),
            scrollback: field(cx, win),
            keepalive: field(cx, win),
            timeout: field(cx, win),
            forwards: Vec::new(),
            double_click: None,
            mode: picker(
                vec![
                    "server.inherit",
                    "server.layout.files",
                    "server.layout.terminal",
                    "server.layout.both",
                ],
                cx,
                win,
            ),
            view: picker(
                vec![
                    "server.inherit",
                    "server.layout.detail",
                    "server.layout.brief",
                    "navigation.mode.tree",
                    "navigation.mode.columns",
                ],
                cx,
                win,
            ),
            target: picker(
                vec![
                    "server.layout.tab",
                    "server.layout.split",
                    "server.layout.below",
                    "server.layout.neighbor",
                    "server.catalog.active",
                ],
                cx,
                win,
            ),
            favorite: false,
            unlocked: None,
            jump: None,
            authentication: picker(
                vec![
                    "ssh_password_key",
                    "ssh_public_auto",
                    "ssh_prompts_auto",
                    "ssh_only_name",
                    "ssh_only_key",
                    "ssh_only_password",
                    "ssh_agent",
                    "ssh_pageant",
                    "ssh_interactive",
                ],
                cx,
                win,
            ),
            changes: BTreeSet::new(),
            error: None,
        };
        cx.observe_in(&manager.store, win, |m, store, win, cx| {
            let state = store.read(cx);

            if m.sidebar || m.page == Page::Summary {
                m.selected = state.cursor;
            }
            if !state.busy
                && let Some(source) = m.pending_import.take()
            {
                m.request_import(source, win, cx);
            }
            cx.notify();
        })
        .detach();
        if let Some(workspace) = manager.owner.upgrade() {
            cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        }
        cx.subscribe(&manager.search, |m, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                m.collapsed_search_groups.clear();
                m.error = None;
                cx.notify();
            }
        })
        .detach();
        for f in [
            &manager.name,
            &manager.host,
            &manager.user,
            &manager.port,
            &manager.key,
            &manager.group,
            &manager.remote,
            &manager.local,
            &manager.cols,
            &manager.rows,
            &manager.scrollback,
            &manager.keepalive,
            &manager.timeout,
            &manager.storage.endpoint,
            &manager.storage.bucket,
            &manager.storage.region,
            &manager.storage.prefix,
            &manager.storage.profile,
            &manager.storage.access,
            &manager.storage.secret,
            &manager.storage.token,
            &manager.storage.web_password,
            &manager.storage.web_user,
        ] {
            cx.subscribe(f, |m, _, ev, cx| {
                if matches!(ev, InputEvent::Change) {
                    m.error = None;
                    m.storage.reset_test();
                    cx.notify();
                }
            })
            .detach();
        }
        cx.subscribe_in(
            &manager.storage.kind,
            win,
            |m, _, _: &SelectEvent<_>, win, cx| {
                for f in [
                    &m.storage.web_password,
                    &m.storage.access,
                    &m.storage.secret,
                    &m.storage.token,
                    &m.password,
                ] {
                    f.update(cx, |field, cx| field.set_value("", win, cx));
                }
                m.error = None;
                m.storage.reset_test();
                cx.notify();
            },
        )
        .detach();
        // Never reinterpret an entered key passphrase as a server password.
        // A changed target or method requires a fresh secret.
        for field in [&manager.host, &manager.user, &manager.port, &manager.key] {
            cx.subscribe_in(field, win, |m, _, event, win, cx| {
                if matches!(event, InputEvent::Change) && !m.password.read(cx).value().is_empty() {
                    m.password
                        .update(cx, |field, cx| field.set_value("", win, cx));
                    m.unlocked = None;
                    cx.notify();
                }
            })
            .detach();
        }
        cx.subscribe_in(
            &manager.authentication,
            win,
            |m, _, _: &SelectEvent<_>, win, cx| {
                m.password
                    .update(cx, |field, cx| field.set_value("", win, cx));
                m.unlocked = None;
                m.error = None;
                cx.notify();
            },
        )
        .detach();
        // Only a user confirmation replaces color overrides. Loading a profile
        // sets the picker value silently and restores its own custom colors.
        cx.subscribe_in(&manager.scheme, win, |m, _, _: &SelectEvent<_>, win, cx| {
            m.appearance.load_colors(&Preferences::default(), win, cx);
            m.error = None;
            cx.notify();
        })
        .detach();
        for f in [
            &manager.storage.auth,
            &manager.mode,
            &manager.emulation,
            &manager.view,
            &manager.target,
        ] {
            cx.subscribe(f, |m, _, _: &SelectEvent<_>, cx| {
                m.error = None;
                m.storage.reset_test();
                cx.notify();
            })
            .detach();
        }
        manager
    }

    fn fill_editor(&mut self, id: Option<u64>, win: &mut Window, cx: &mut Context<Self>) {
        let profile = id
            .and_then(|id| self.store.read(cx).data.profile(id))
            .cloned();
        self.fill_profile(profile, win, cx);
    }

    fn fill_profile(&mut self, profile: Option<Profile>, win: &mut Window, cx: &mut Context<Self>) {
        self.selected = profile.as_ref().map(|p| p.id);
        self.unlocked = None;
        self.jump = None;
        self.favorite = profile.as_ref().is_some_and(|p| p.favorite);
        let auth = match profile.as_ref().and_then(|p| p.agent.as_deref()) {
            Some("ssh_pageant") => "ssh_pageant",
            Some("ssh_interactive") => "ssh_interactive",
            Some("ssh_agent") => "ssh_agent",
            Some("ssh_public_auto") => "ssh_public_auto",
            Some("ssh_prompts_auto") => "ssh_prompts_auto",
            Some("ssh_only_name") => "ssh_only_name",
            Some("ssh_only_key") => "ssh_only_key",
            Some("ssh_only_password") => "ssh_only_password",
            _ => "ssh_password_key",
        };
        self.authentication
            .update(cx, |field, cx| field.set_selected_value(&auth, win, cx));
        self.page = Page::Account;
        self.changes.clear();
        self.error = None;
        let p = profile.as_ref();
        self.storage
            .select(p.and_then(|p| p.storage.as_ref()), win, cx);
        for (field, value) in [
            (&self.name, p.map(|p| p.name.clone())),
            (&self.host, p.map(|p| p.host.clone())),
            (&self.port, Some(p.map_or(22, |p| p.port).to_string())),
            (&self.user, p.map(|p| p.user.clone())),
            (&self.key, p.map(|p| p.private_key.clone())),
            (&self.group, p.map(|p| p.group.clone())),
            (&self.password, None),
        ] {
            field.update(cx, |f, cx| f.set_value(value.unwrap_or_default(), win, cx));
        }
        self.resolve_key_name(cx);
        self.set_prefs(&profile.map(|p| p.prefs).unwrap_or_default(), win, cx);
    }

    fn choose(&mut self, id: Option<u64>, win: &mut Window, cx: &mut Context<Self>) {
        self.fill_editor(id, win, cx);
        if let Some(id) = self.selected {
            self.point_to(id, cx);
        }
        let focus = if self.storage.settings(cx).is_some() {
            &self.storage.bucket
        } else if self.selected.is_some() {
            &self.password
        } else {
            &self.host
        };
        focus.update(cx, |f, cx| f.focus(win, cx));
        cx.notify();
    }

    fn gateway(&self, cx: &App) -> Option<Arc<Live>> {
        let owner = self.owner.upgrade()?;
        let w = owner.read(cx);
        let session = w.files.get(&self.anchor)?.session.as_ref()?;
        (session.has_ssh_transport() && !w.locked(self.anchor, cx)).then(|| session.clone())
    }

    fn disabled_reason(&self, cx: &App) -> Option<&'static str> {
        if let Some(selected) = self
            .selected
            .and_then(|id| self.store.read(cx).data.profile(id))
        {
            return selected.disabled_reason();
        }
        storage_form::available_kinds()
            .next()
            .is_none()
            .then_some("plugins.unavailable")
    }

    pub(super) fn set_split(&mut self, axis: SplitAxis, win: &mut Window, cx: &mut Context<Self>) {
        let key = if axis == SplitAxis::Rows {
            "server.layout.below"
        } else {
            "server.layout.split"
        };
        self.target
            .update(cx, |field, cx| field.set_selected_value(&key, win, cx));
    }

    fn destination(&self, cx: &App) -> Destination {
        match value(&self.target, cx) {
            "server.layout.split" => Destination::Split(SplitAxis::Columns),
            "server.layout.below" => Destination::Split(SplitAxis::Rows),
            "server.layout.neighbor" => Destination::Neighbor,
            "server.catalog.active" => Destination::Active,
            _ => Destination::Tab,
        }
    }

    fn profile_destination(&self, cx: &App) -> Destination {
        match self.destination(cx) {
            Destination::Split(axis) => Destination::Split(axis),
            _ => Destination::Tab,
        }
    }

    fn connection(&mut self, cx: &mut Context<Self>) -> Option<Request> {
        if let Some(reason) = self.disabled_reason(cx) {
            self.error = Some(reason);
            cx.notify();
            return None;
        }
        if self.store.read(cx).busy {
            return None;
        }
        if self.page == Page::Summary {
            let data = &self.store.read(cx).data;
            let mut request =
                Request::from_profile(data.profile(self.selected?)?, data, self.anchor);
            request.target = self.profile_destination(cx);
            return Some(request);
        }
        if matches!(self.page, Page::Batch | Page::Defaults) {
            self.error = Some("server.edit.apply_first");
            cx.notify();
            return None;
        }
        let profile = self.profile(cx);
        if let Err(key) = profile.validate() {
            self.error = Some(key);
            cx.notify();
            return None;
        }
        let data = &self.store.read(cx).data;
        let id = self.selected.filter(|id| {
            data.profile(*id)
                .is_some_and(|saved| saved.same_endpoint(&profile))
        });
        let target = self.destination(cx);
        if target == Destination::Active
            && self.owner.upgrade().is_some_and(|w| {
                w.read(cx).files.get(&self.anchor).is_none_or(|slot| {
                    (slot.pinned && slot.resume.is_none()) || slot.pane.read(cx).path_locked()
                })
            })
        {
            self.error = Some("server.edit.replace_error");
            cx.notify();
            return None;
        }
        if !self.valid_access(cx) {
            self.error = Some("vault.changed");
            cx.notify();
            return None;
        }
        let credentials = match self.storage.credentials(cx) {
            Ok(c) => c,
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                return None;
            }
        };
        let via = if profile.storage.is_none()
            && let Some(chosen) = self.jump.as_ref()
        {
            let Some(gateway) = self
                .gateway(cx)
                .filter(|live| std::sync::Weak::ptr_eq(chosen, &Arc::downgrade(live)))
                .and_then(|live| live.connection.as_ref()?.gateway())
            else {
                self.error = Some("ssh.jump.gone");
                cx.notify();
                return None;
            };
            Some(gateway)
        } else {
            None
        };
        let secret = if profile.storage.is_none()
            && matches!(
                profile.agent.as_deref(),
                None | Some("ssh_only_key" | "ssh_only_password")
            ) {
            self.password.read(cx).value().to_string()
        } else {
            String::new()
        };
        let mut prefs = profile.connection_prefs(&data.defaults);
        let channels = SshChannels::current();
        if profile.storage.is_none() && !channels.both() {
            // The editor displays just the one available channel. Keep the
            // stored preference for when the other module is enabled again.
            prefs.mode = channels.resolve(None);
        }
        Some(Request {
            via,
            method: profile.method(!secret.is_empty()),
            original: id
                .and_then(|id| data.profile(id))
                .unwrap_or(&profile)
                .clone(),
            keys: data.keys_for(&profile),
            storage: profile.storage.clone(),
            credentials,
            options: profile.options(secret),
            profile: id,
            prefs,
            target,
            restored: false,
            follow_previous: false,
            anchor: self.anchor,
            quick_connect: None,
            replace: self.owner.upgrade().and_then(|w| {
                w.read(cx)
                    .files
                    .get(&self.anchor)
                    .map(|s| s.pane.entity_id())
            }),
        })
    }

    fn persist(
        &mut self,
        next: Catalog,
        select: Option<u64>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_catalog(next, select, false, win, cx);
    }

    fn save_catalog(
        &mut self,
        next: Catalog,
        select: Option<u64>,
        importing: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_catalog(
            next,
            select,
            if importing {
                CatalogChange::Import
            } else {
                CatalogChange::Save
            },
            win,
            cx,
        );
    }

    fn commit_catalog(
        &mut self,
        next: Catalog,
        select: Option<u64>,
        change: CatalogChange,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = self.store.read(cx);
        let Some(path) = store.path.clone().filter(|_| !store.busy) else {
            return;
        };
        if let Err(error) = next.validate() {
            self.error = Some(error);
            cx.notify();
            return;
        }
        let before = store.data.clone();
        let close_after_save = !self.sidebar
            && self.page != Page::Summary
            && !matches!(change, CatalogChange::Palette);
        let importing = matches!(change, CatalogChange::Import);
        let store = self.store.clone();
        self.error = None;
        store.update(cx, |s, cx| {
            s.busy = true;
            s.error = None;
            cx.notify();
        });
        let job = cx.background_spawn(async move {
            if importing {
                catalog::save_change(&path, &before, next, true)
            } else {
                catalog::save(&path, &before, next)
            }
        });
        cx.spawn_in(win, async move |m, cx| {
            let result = job.await;
            let success = result.is_ok();
            store.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(data) => {
                        if matches!(&change, CatalogChange::Batch(ids) if ids == &s.checked) {
                            s.checked.clear();
                            s.checked_groups.clear();
                        }
                        s.can_undo_import = importing;
                        data.publish_terminal_appearance(&s.data, cx);
                        s.replace_data(data, cx);
                        if let CatalogChange::Move(manual, group) = change {
                            s.finish_move(manual, group, cx);
                        }
                    }
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
            if success {
                let _ = m.update_in(cx, |m, win, cx| {
                    if close_after_save {
                        if let Some(id) = select
                            && m.page != Page::Defaults
                        {
                            m.point_to(id, cx);
                        }
                        m.close_form(win, cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn select_search(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| {
            field.focus(win, cx);
            field.select_all(win, cx);
        });
    }

    pub(super) fn focus_search(&self, win: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| field.focus(win, cx));
    }

    fn pin(&self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.sidebar {
            win.close_dialog(cx);
        }
        let store = self.store.clone();
        let _ = self.owner.update(cx, |w, cx| {
            if w.servers.is_none() {
                w.servers = Some(Self::sidebar(w, Some(store), win, cx));
            }
            w.server_view.visible = true;
            w.server_view.pinned = !w.server_view.pinned;
            w.expanded = false;
            if w.server_view.pinned && !w.server_view.commands_visible {
                win.focus(&w.focus, cx);
            } else {
                win.focus(&w.server_focus, cx);
            }
            cx.notify();
        });
    }
}

fn value(picker: &Picker, cx: &App) -> &'static str {
    picker
        .read(cx)
        .selected_value()
        .copied()
        .unwrap_or("server.inherit")
}

fn text(field: &Field, cx: &App) -> String {
    field.read(cx).value().trim().to_owned()
}

impl Workspace {
    pub(super) fn remember_connection(&self, id: u64, cx: &mut Context<Self>) {
        let Ok(path) = settings::config_file("ssh-profiles.json") else {
            return;
        };
        let job = cx.background_spawn(async move { catalog::connected(&path, id) });
        cx.spawn(async move |w, cx| {
            let result = job.await;
            let _ = w.update(cx, |w, cx| {
                match result {
                    Ok(data) => {
                        if let Some(store) = w
                            .servers
                            .as_ref()
                            .map(|manager| manager.read(cx).store.clone())
                            .or_else(|| w.server_store.0.get().cloned())
                        {
                            store.update(cx, |s, cx| {
                                if !s.busy {
                                    s.replace_data(data, cx);
                                    cx.notify();
                                }
                            });
                        }
                    }
                    Err(_) => w.notice = Some(label("ssh.profile.write_error")),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Manager {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = (win.viewport_size().height - px(165.)).clamp(px(205.), win.rem_size() * 54.);
        if let Some((_, editor)) = &self.appearance.editor {
            return div()
                .flex()
                .flex_col()
                .gap_3()
                .h(height)
                .child(div().min_h_0().flex_1().child(editor.clone()))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("design-cancel")
                                .label(label("common.cancel"))
                                .on_click(
                                    cx.listener(|m, _, win, cx| m.finish_design(false, win, cx)),
                                ),
                        )
                        .child(
                            Button::new("design-apply")
                                .primary()
                                .label(label("common.apply"))
                                .on_click(
                                    cx.listener(|m, _, win, cx| m.finish_design(true, win, cx)),
                                ),
                        ),
                );
        }
        let error = self.error.or(self.store.read(cx).error);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_sm()
            .overflow_hidden()
            .when(self.sidebar, |d| d.size_full().p_2())
            .when(self.page == Page::Credentials, |d| {
                d.child(self.credentials_form(cx))
            })
            .when(self.page != Page::Credentials, |d| {
                d.when(!self.sidebar, |d| d.h(height)).child(
                    if self.sidebar || self.page == Page::Summary {
                        self.tree(win, cx)
                    } else {
                        self.editor(cx)
                    },
                )
            })
            .when_some(error, |d, k| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(label(k)),
                )
            })
    }
}
