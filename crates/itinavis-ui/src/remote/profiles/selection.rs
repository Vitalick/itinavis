use super::*;
use gpui_kit::component::button::ButtonVariant;
use itinavis_ui_components::ButtonGroup;
use std::rc::Rc;

#[cfg(test)]
mod tests;

// On release show the single row immediately. If the OS reports a second
// click on that row, launch the set that was selected before the first one.
pub(super) struct DoubleClickSelection {
    row: u64,
    profiles: BTreeSet<u64>,
    groups: BTreeSet<String>,
}

impl Store {
    pub(super) fn mark_count(&self) -> usize {
        self.checked.len() + self.checked_groups.len()
    }

    pub(super) fn prune_marks(&mut self) {
        self.data
            .retain_complete_groups(&self.checked, &mut self.checked_groups);
    }

    pub(super) fn clear_empty_cursor(&mut self) {
        if self.mark_count() == 0 {
            self.cursor = None;
            self.group_cursor = None;
        }
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize)]
pub(super) enum Target {
    Profile(u64),
    Group(String),
    Selection,
    All,
}

/// Freeze every affected row. Never widen a deletion to encompass an entry
/// added after the confirmation opened, even in a collapsed subtree.
#[derive(PartialEq, Eq)]
struct Removal {
    target: Target,
    ids: BTreeSet<u64>,
    profiles: Vec<Profile>,
    groups: BTreeSet<String>,
}

impl Removal {
    fn new(
        data: &Catalog,
        checked: &BTreeSet<u64>,
        checked_groups: &BTreeSet<String>,
        target: Target,
    ) -> Option<Self> {
        let profiles: Vec<_> = data
            .profiles
            .iter()
            .filter(|p| match &target {
                Target::Profile(id) => *id == p.id,
                Target::Group(group) => tree::group_contains(group, &p.group),
                Target::Selection => checked.contains(&p.id),
                Target::All => true,
            })
            .cloned()
            .collect();
        let ids = profiles.iter().map(|p| p.id).collect::<BTreeSet<_>>();
        let groups: BTreeSet<_> = data
            .groups
            .iter()
            .filter(|name| match &target {
                Target::Profile(_) => false,
                Target::Group(group) => tree::group_contains(group, name),
                Target::Selection => checked_groups.contains(*name),
                Target::All => true,
            })
            .cloned()
            .collect();
        if ids.is_empty() && groups.is_empty()
            || matches!(&target, Target::Group(group) if !groups.contains(group))
            || target == Target::Selection && (ids != *checked || groups != *checked_groups)
        {
            return None;
        }
        Some(Self {
            target,
            ids,
            profiles,
            groups,
        })
    }

    fn apply(
        &self,
        data: &Catalog,
        checked: &BTreeSet<u64>,
        checked_groups: &BTreeSet<String>,
    ) -> Result<Catalog, &'static str> {
        if Self::new(data, checked, checked_groups, self.target.clone()).as_ref() != Some(self) {
            return Err("server.edit.delete_changed");
        }
        let mut next = data.clone();
        next.remove(&self.ids);
        next.groups.retain(|name| !self.groups.contains(name));
        // A newly added child of a checked group must abort the deletion.
        next.validate().map_err(|_| "server.edit.delete_changed")?;
        Ok(next)
    }

    fn title(&self) -> String {
        label(match &self.target {
            Target::All => "server.selection.clear_confirm",
            _ if self.ids.is_empty() && self.groups.len() == 1 => "server.groups.delete",
            Target::Group(_) => "server.selection.delete_subtree",
            _ if !self.groups.is_empty() => "server.selection.delete_items",
            _ if self.ids.len() == 1 => "server.edit.delete",
            _ => "server.edit.delete_many",
        })
    }
}

fn counts(profiles: usize, groups: usize) -> String {
    let mut parts = Vec::new();
    if profiles > 0 {
        parts.push(format!("{} · {profiles}", label("server.catalog.profiles")));
    }
    if groups > 0 {
        parts.push(format!("{} · {groups}", label("server.catalog.groups")));
    }
    parts.join("   ")
}

impl Manager {
    fn current_target(&self, cx: &App) -> Option<Target> {
        let store = self.store.read(cx);
        if store.busy || store.path.is_none() || self.filter == Filter::Live {
            return None;
        }
        if store.mark_count() != 0 {
            return Some(Target::Selection);
        }
        self.visible_target(cx)
    }

    pub(super) fn can_remove_current(&self, cx: &App) -> bool {
        self.current_target(cx).is_some()
    }

    pub(super) fn remove_current(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.current_target(cx) {
            self.confirm_removal(target, win, cx);
        }
    }

    pub(super) fn clear_catalog(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.confirm_removal(Target::All, win, cx);
    }

    pub(super) fn remove_group(&mut self, group: String, win: &mut Window, cx: &mut Context<Self>) {
        self.confirm_removal(Target::Group(group), win, cx);
    }

    pub(super) fn remove_profiles(
        &mut self,
        single: Option<u64>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm_removal(single.map_or(Target::Selection, Target::Profile), win, cx);
    }

    fn confirm_removal(&mut self, target: Target, win: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        if store.busy || store.path.is_none() {
            return;
        }
        let Some(removal) =
            Removal::new(&store.data, &store.checked, &store.checked_groups, target)
        else {
            self.error = Some("server.edit.delete_changed");
            cx.notify();
            return;
        };
        let owner = cx.weak_entity();
        let workspace = self.owner.clone();
        let removal = Rc::new(removal);
        win.open_alert_dialog(cx, move |dialog, win, cx| {
            let owner = owner.clone();
            let removal = removal.clone();
            let all = removal.target == Target::All;
            let active = workspace.upgrade().map_or(0, |w| {
                w.read(cx)
                    .files
                    .values()
                    .filter(|tab| {
                        tab.session
                            .as_ref()
                            .and_then(|s| s.profile)
                            .is_some_and(|id| removal.ids.contains(&id))
                    })
                    .count()
            });
            dialog
                .confirm()
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 32.))
                .title(removal.title())
                .footer(
                    buttons(if all {
                        "server.selection.clear_confirm_button"
                    } else {
                        "menu.items.delete"
                    })
                    .ok_variant(ButtonVariant::Danger),
                )
                .when(all, |d| {
                    d.child(
                        div()
                            .id("server-clear-scope")
                            .test_support()
                            .text_sm()
                            .child(label("server.selection.clear_scope")),
                    )
                })
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(counts(removal.ids.len(), removal.groups.len())),
                )
                .child(
                    div()
                        .id("server-remove-list")
                        .max_h((win.viewport_size().height * 0.4).min(win.rem_size() * 17.))
                        .overflow_y_scroll()
                        .text_sm()
                        .children(removal.groups.iter().map(|path| {
                            div()
                                .id(SharedString::from(format!("server-remove-group-{path}")))
                                .test_support()
                                .py_1()
                                .child(format!("{path}/"))
                        }))
                        .children(removal.profiles.iter().map(|p| {
                            let name = if p.group.is_empty() {
                                p.name.clone()
                            } else {
                                format!("{}/{}", p.group, p.name)
                            };
                            div()
                                .id(("server-remove-item", p.id as usize))
                                .test_support()
                                .py_1()
                                .child(div().child(name))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(p.caption()),
                                )
                        })),
                )
                .when(active != 0, |dialog| {
                    dialog.child(
                        div()
                            .id("server-remove-live")
                            .test_support()
                            .text_sm()
                            .child(format!("{} · {active}", label("server.edit.delete_live"))),
                    )
                })
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |m, cx| {
                        let store = m.store.read(cx);
                        if !store.busy
                            && store.path.is_some()
                            && let Ok(next) =
                                removal.apply(&store.data, &store.checked, &store.checked_groups)
                        {
                            m.persist(next, None, win, cx);
                        } else {
                            m.error = Some("server.edit.delete_changed");
                            cx.notify();
                        }
                    });
                    true
                })
        });
    }

    pub(super) fn select_server(
        &mut self,
        id: u64,
        event: &ClickEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = self.server_context.double_click_selection.take();
        let modifiers = event.modifiers();
        let extend = modifiers.control || modifiers.platform;
        if modifiers.shift {
            self.select_range(Target::Profile(id), extend, cx);
            return;
        }
        if extend {
            let data = &self.store.read(cx).data;
            if data.profile(id).is_none_or(Profile::unavailable) {
                return;
            }
            self.check(cx, |selected| {
                if !selected.remove(&id) {
                    selected.insert(id);
                }
            });
            return;
        }
        if event.click_count() == 2 {
            if let Some(previous) = previous.filter(|selection| selection.row == id) {
                self.store.update(cx, |store, cx| {
                    if store.mark_count() == 1 && store.checked.contains(&id) {
                        store.checked = previous.profiles;
                        store.checked.retain(|id| store.data.profile(*id).is_some());
                        store.checked_groups = previous.groups;
                        store.prune_marks();
                        cx.notify();
                    }
                });
            }
            self.open_row(id, win, cx);
            return;
        }
        if !self.sidebar && self.page != Page::Summary {
            // Drop all credentials from the previous editor, including storage keys.
            self.fill_editor(None, win, cx);
        }
        self.page = Page::Summary;
        self.point_to(id, cx);
        self.server_context.double_click_selection = self.store.update(cx, |store, cx| {
            let selected = store.checked.contains(&id) && store.mark_count() > 1;
            let profiles = std::mem::take(&mut store.checked);
            let groups = std::mem::take(&mut store.checked_groups);
            if store.data.profile(id).is_some_and(|p| !p.unavailable()) {
                store.checked.insert(id);
            }
            cx.notify();
            selected.then_some(DoubleClickSelection {
                row: id,
                profiles,
                groups,
            })
        });
        self.error = None;
        cx.notify();
    }

    pub(super) fn open_row(&mut self, id: u64, win: &mut Window, cx: &mut Context<Self>) {
        let single = (!self.store.read(cx).checked.contains(&id)).then_some(id);
        self.open_servers(single, None, win, cx);
    }

    fn open_servers(
        &mut self,
        single: Option<u64>,
        mode: Option<Mode>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let anchor = if self.sidebar {
            owner.read(cx).active
        } else {
            self.anchor
        };
        match self.server_requests(single, mode, cx) {
            Ok(requests) => {
                self.open_server_tabs(requests, anchor, self.profile_destination(cx), win, cx)
            }
            Err(reason) => {
                self.error = Some(reason);
                cx.notify();
            }
        }
    }

    pub(super) fn server_requests(
        &self,
        single: Option<u64>,
        mode: Option<Mode>,
        cx: &App,
    ) -> Result<Vec<Request>, &'static str> {
        let store = self.store.read(cx);
        if store.busy {
            return Ok(Vec::new());
        }
        let mut requests = Vec::new();
        for profile in self.launch_profiles(single, store) {
            if let Some(reason) = profile.disabled_reason() {
                return Err(reason);
            }
            let mode = mode.unwrap_or_else(|| profile.list_action(&store.data.defaults));
            if mode != Mode::Files && profile.storage.is_some() {
                return Err("server.selection.files_only");
            }
            let mut request = Request::from_profile(profile, &store.data, self.anchor);
            // Row actions override the resolved mode for this attempt only.
            request.prefs.mode = Some(mode);
            request.prepare_plugins()?;
            request.follow_previous = !requests.is_empty();
            requests.push(request);
        }
        Ok(requests)
    }

    pub(super) fn open_server_tabs(
        &self,
        mut requests: Vec<Request>,
        anchor: PaneId,
        destination: Destination,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if requests.is_empty() || self.store.read(cx).busy {
            return;
        }
        for request in &mut requests {
            request.anchor = anchor;
            request.target = destination;
        }
        if !self.sidebar {
            win.close_dialog(cx);
        }
        let owner = self.owner.clone();
        let store = self.store.clone();
        win.defer(cx, move |win, cx| {
            Self::queue_profiles(owner, store, requests, win, cx)
        });
    }

    pub(super) fn connect_button(
        &self,
        key: impl Into<ElementId>,
        single: Option<u64>,
        mode: Mode,
        storage: bool,
        cx: &Context<Self>,
    ) -> Button {
        let (icon, hint) = match mode {
            Mode::Files if storage => (assets::IconName::FolderOpen, "server.open.files"),
            Mode::Files => (assets::IconName::FolderOpen, "server.open.sftp"),
            Mode::Terminal => (assets::IconName::Terminal, "server.open.ssh"),
            Mode::Both => (assets::IconName::Rows2, "server.open.pair"),
        };
        let hint = label(hint);
        let store = self.store.read(cx);
        let disabled = store.busy || (single.is_none() && store.checked.is_empty());
        Button::new(key)
            .xsmall()
            .icon(icon)
            .tooltip(hint.clone())
            .accessibility_label(hint)
            .disabled(disabled)
            .when(self.sidebar && !disabled && mode != Mode::Both, |button| {
                self.server_drag_source(
                    button,
                    single.map_or(Target::Selection, Target::Profile),
                    Some(mode),
                    cx,
                )
            })
            .on_click(cx.listener(move |m, _, win, cx| m.open_servers(single, Some(mode), win, cx)))
    }

    pub(super) fn selection_actions(&self, cx: &Context<Self>) -> AnyElement {
        let store = self.store.read(cx);
        let channels = SshChannels::current();
        let storage = store
            .data
            .profiles
            .iter()
            .any(|p| store.checked.contains(&p.id) && p.storage.is_some());
        let can_open_files = store
            .data
            .profiles
            .iter()
            .filter(|p| store.checked.contains(&p.id))
            .all(|p| !p.unavailable() && (p.storage.is_some() || channels.files));
        let mut count = if store.checked_groups.is_empty() {
            let count = if store.checked.is_empty() {
                usize::from(self.visible_target(cx).is_some())
            } else {
                store.checked.len()
            };
            label("common.marked_count").replace("{count}", &count.to_string())
        } else {
            counts(store.checked.len(), store.checked_groups.len())
        };
        if storage {
            let hint = label(if can_open_files {
                "server.selection.files_only"
            } else {
                "plugins.unavailable"
            });
            count = format!("{count} · {hint}");
        }
        let actions = ButtonGroup::new("server-open-selected")
            .when(!storage && channels.terminal, |g| {
                g.child(self.connect_button("server-open-ssh", None, Mode::Terminal, false, cx))
            })
            .when(!storage && channels.both(), |g| {
                g.child(self.connect_button("server-open-many", None, Mode::Both, false, cx))
            })
            .when(can_open_files, |g| {
                g.child(self.connect_button("server-open-files", None, Mode::Files, storage, cx))
            })
            .flex_shrink_0();
        // Keep the first row under the pointer when the first mark appears mid-gesture.
        crate::sidebar_tree::selection_summary("server-selection-count", count)
            .min_h_6()
            .child(actions)
            .into_any_element()
    }
}
