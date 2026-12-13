use super::*;
use catalog::{Catalog, Profile};
use gpui_kit::component::{
    IndexPath,
    checkbox::Checkbox,
    select::{Select, SelectEvent, SelectItem, SelectState},
};
use itinavis_terminal::Scheme;
use std::collections::BTreeSet;

mod editor;
mod legacy;
mod rclone_picker;
mod s3_picker;
mod storage_form;
#[cfg(test)]
mod tests;
mod tree;
mod vault;

pub(super) struct Store {
    path: Option<PathBuf>,
    data: Catalog,
    busy: bool,
    error: Option<&'static str>,
}

impl Store {
    fn open(path: std::io::Result<PathBuf>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let job = cx.background_spawn(async move {
                path.and_then(|path| catalog::load(&path).map(|data| (path, data)))
            });
            cx.spawn(async move |store: WeakEntity<Self>, cx| {
                let result = job.await;
                let _ = store.update(cx, |store, cx| {
                    store.busy = false;
                    match result {
                        Ok((path, data)) => {
                            store.path = Some(path);
                            store.data = data;
                        }
                        Err(_) => store.error = Some("ssh_read_error"),
                    }
                    cx.notify();
                });
            })
            .detach();
            Self {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Account,
    Options,
    Defaults,
    Batch,
}

#[derive(Clone)]
struct Choice(&'static str);

impl SelectItem for Choice {
    type Value = &'static str;
    fn value(&self) -> &Self::Value {
        &self.0
    }
    fn title(&self) -> SharedString {
        if Emulation::ALL.iter().any(|e| e.term() == self.0) {
            return self.0.into();
        }
        label(self.0).into()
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
    filter: Filter,
    page: Page,
    search: Field,
    collapsed: BTreeSet<String>,
    checked: BTreeSet<u64>,
    selected: Option<u64>,
    name: Field,
    host: Field,
    user: Field,
    port: Field,
    key: Field,
    password: Field,
    group: Field,
    local: Field,
    remote: Field,
    scheme: Picker,
    emulation: Picker,
    view: Picker,
    mode: Picker,
    target: Picker,
    favorite: bool,
    authentication: Picker,
    unlocked: Option<String>,
    jump: Option<std::sync::Weak<Live>>,
    changes: BTreeSet<&'static str>,
    error: Option<&'static str>,
}

impl Manager {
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
            .unwrap_or_else(|| Store::open(settings::config_file("ssh-profiles.json"), cx));
        Self::dialog(store, tab, selected, w.active, win, cx)
    }

    fn dialog(
        store: Entity<Store>,
        tab: Option<tabs::TabId>,
        selected: Option<u64>,
        active: tabs::TabId,
        win: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let owner = cx.weak_entity();
        let anchor = tab.unwrap_or(active);
        let form = cx.new(|cx| Self::new(owner.clone(), store, anchor, false, win, cx));
        form.update(cx, |f, cx| {
            if tab.is_some() {
                f.target.update(cx, |field, cx| {
                    field.set_selected_value(&"server_tab", win, cx)
                });
            }
            if selected.is_some() {
                f.choose(selected, win, cx);
            }
        });
        let dialog_form = form.clone();
        win.open_alert_dialog(cx, move |dialog, win, _| {
            let owner = owner.clone();
            let form = dialog_form.clone();
            let width = (win.viewport_size().width - px(32.)).min(win.rem_size() * 54.);
            dialog
                .confirm()
                .width(width)
                .title(label("ssh_manager"))
                .button_props(buttons("login"))
                .child(form.clone())
                .on_ok(move |_, win, cx| {
                    let Some(request) = form.update(cx, |f, cx| f.connection(cx)) else {
                        return false;
                    };
                    let owner = owner.clone();
                    win.defer(cx, move |win, cx| {
                        let _ =
                            owner.update(cx, |w, cx| w.queue_connections(vec![request], win, cx));
                    });
                    true
                })
        });
        let field = if form.read(cx).storage.settings(cx).is_some() {
            form.read(cx).storage.bucket.clone()
        } else if selected.is_some() {
            form.read(cx).password.clone()
        } else {
            form.read(cx).host.clone()
        };
        win.on_next_frame(move |win, cx| field.update(cx, |f, cx| f.focus(win, cx)));
        form
    }

    pub(super) fn load_saved_tab(
        &mut self,
        profile: Option<u64>,
        mode: &'static str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let apply = move |m: &mut Self, win: &mut Window, cx: &mut Context<Self>| {
            m.choose(profile, win, cx);
            m.target.update(cx, |field, cx| {
                field.set_selected_value(&"server_active", win, cx)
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
        let store =
            store.unwrap_or_else(|| Store::open(settings::config_file("ssh-profiles.json"), cx));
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
        let mut schemes = vec!["server_inherit"];
        schemes.extend(Scheme::ALL.map(|s| s.key()));
        let mut emulations = vec!["server_inherit"];
        emulations.extend(Emulation::ALL.map(Emulation::term));
        let manager = Self {
            storage: storage_form::StorageForm::new(win, cx),
            owner,
            store,
            anchor,
            sidebar,
            filter: Filter::All,
            page: Page::Account,
            search: cx.new(|cx| InputState::new(win, cx).placeholder(label("server_search"))),
            collapsed: BTreeSet::new(),
            checked: BTreeSet::new(),
            selected: None,
            name: cx.new(|cx| InputState::new(win, cx).placeholder(label("ssh_quick"))),
            host: field(cx, win),
            user: field(cx, win),
            key: field(cx, win),
            port: cx.new(|cx| InputState::new(win, cx).default_value("22")),
            password: cx.new(|cx| InputState::new(win, cx).masked(true)),
            group: field(cx, win),
            local: field(cx, win),
            remote: field(cx, win),
            scheme: picker(schemes, cx, win),
            emulation: picker(emulations, cx, win),
            mode: picker(
                vec![
                    "server_inherit",
                    "server_files",
                    "server_terminal",
                    "server_both",
                ],
                cx,
                win,
            ),
            view: picker(
                vec![
                    "server_inherit",
                    "server_detail",
                    "server_brief",
                    "nav_tree",
                    "nav_columns",
                ],
                cx,
                win,
            ),
            target: picker(
                vec![
                    "server_split",
                    "server_tab",
                    "server_neighbor",
                    "server_active",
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
        cx.observe(&manager.store, |_, _, cx| cx.notify()).detach();
        if let Some(workspace) = manager.owner.upgrade() {
            cx.observe(&workspace, |m, _, cx| {
                if m.filter == Filter::Live {
                    cx.notify();
                }
            })
            .detach();
        }
        for f in [
            &manager.search,
            &manager.name,
            &manager.host,
            &manager.user,
            &manager.port,
            &manager.key,
            &manager.group,
            &manager.remote,
            &manager.local,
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
        for f in [
            &manager.storage.auth,
            &manager.authentication,
            &manager.mode,
            &manager.scheme,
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

    fn choose(&mut self, id: Option<u64>, win: &mut Window, cx: &mut Context<Self>) {
        let profile = id
            .and_then(|id| self.store.read(cx).data.profile(id))
            .cloned();
        self.selected = profile.as_ref().map(|p| p.id);
        self.unlocked = None;
        self.jump = None;
        self.favorite = profile.as_ref().is_some_and(|p| p.favorite);
        let auth = match profile.as_ref().and_then(|p| p.agent.as_deref()) {
            Some("ssh_pageant") => "ssh_pageant",
            Some("ssh_interactive") => "ssh_interactive",
            Some("ssh_agent") => "ssh_agent",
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
        self.set_prefs(&profile.map(|p| p.prefs).unwrap_or_default(), win, cx);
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
        (session.has_terminal() && !w.locked(self.anchor, cx)).then(|| session.clone())
    }

    fn unavailable(&self, cx: &App) -> bool {
        self.selected
            .and_then(|id| self.store.read(cx).data.profile(id))
            .is_some_and(Profile::unavailable)
    }

    fn connection(&mut self, cx: &mut Context<Self>) -> Option<Request> {
        if self.unavailable(cx) {
            self.error = Some("storage_unknown");
            cx.notify();
            return None;
        }
        if self.store.read(cx).busy {
            return None;
        }
        if matches!(self.page, Page::Batch | Page::Defaults) {
            self.error = Some("server_apply_first");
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
        let target = match value(&self.target, cx) {
            "server_tab" => Destination::Tab,
            "server_neighbor" => Destination::Neighbor,
            "server_active" => Destination::Active,
            _ => Destination::Split,
        };
        if target == Destination::Active
            && self.owner.upgrade().is_some_and(|w| {
                w.read(cx)
                    .files
                    .get(&self.anchor)
                    .is_none_or(|slot| slot.pinned || slot.pane.read(cx).path_locked())
            })
        {
            self.error = Some("server_replace_error");
            cx.notify();
            return None;
        }
        if !self.valid_access(cx) {
            self.error = Some("vault_changed");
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
                self.error = Some("jump_gone");
                cx.notify();
                return None;
            };
            Some(gateway)
        } else {
            None
        };
        Some(Request {
            via,
            interactive: profile.agent.as_deref() == Some("ssh_interactive"),
            storage: profile.storage.clone(),
            credentials,
            options: profile.options(if profile.storage.is_some() || profile.agent.is_some() {
                String::new()
            } else {
                self.password.read(cx).value().to_string()
            }),
            profile: id,
            prefs: profile.prefs.resolved(&data.defaults),
            target,
            anchor: self.anchor,
            replace: self.owner.upgrade().and_then(|w| {
                w.read(cx)
                    .files
                    .get(&self.anchor)
                    .map(|s| s.pane.entity_id())
            }),
            prompt: false,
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
                    Ok(data) => s.data = data,
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
            if success {
                let _ = m.update_in(cx, |m, win, cx| {
                    m.checked
                        .retain(|id| m.store.read(cx).data.profile(*id).is_some());
                    if !m.sidebar {
                        m.choose(select, win, cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn pin(&self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.sidebar {
            win.close_dialog(cx);
        }
        let store = self.store.clone();
        let _ = self.owner.update(cx, |w, cx| {
            if w.servers.take().is_none() {
                w.servers = Some(Self::sidebar(w, Some(store), win, cx));
            }
            win.focus(&w.focus, cx);
            cx.notify();
        });
    }
}

fn value(picker: &Picker, cx: &App) -> &'static str {
    picker
        .read(cx)
        .selected_value()
        .copied()
        .unwrap_or("server_inherit")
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
                        if let Some(manager) = &w.servers {
                            let store = manager.read(cx).store.clone();
                            store.update(cx, |s, cx| {
                                if !s.busy {
                                    s.data = data;
                                    cx.notify();
                                }
                            });
                        }
                    }
                    Err(_) => w.notice = Some(label("ssh_write_error")),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Manager {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = (win.viewport_size().height - px(154.)).clamp(px(240.), px(464.));
        let error = self.error.or(self.store.read(cx).error);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_sm()
            .overflow_hidden()
            .when(self.sidebar, |d| d.size_full().p_2())
            .when(!self.sidebar, |d| d.h(height))
            .child(
                div()
                    .min_h_0()
                    .flex_1()
                    .flex()
                    .gap_3()
                    .child(self.tree(cx))
                    .when(!self.sidebar, |d| d.child(self.editor(cx))),
            )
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
