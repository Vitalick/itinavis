use super::*;
use gpui_kit::component::button::ButtonVariant;
use itinavis_ui_components::ButtonGroup;
use std::rc::Rc;

#[cfg(test)]
mod tests;

impl Store {
    pub(super) fn mark_count(&self) -> usize {
        self.checked.len() + self.checked_groups.len()
    }

    pub(super) fn prune_marks(&mut self) {
        self.data
            .retain_complete_groups(&self.checked, &mut self.checked_groups);
    }
}

#[derive(Clone, PartialEq, Eq)]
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
            let previous = self.tree_cursor(cx).filter(|&old| {
                old != id
                    && self.store.read(cx).mark_count() == 0
                    && self.visible_servers(cx).contains(&old)
            });
            self.check(cx, |selected| {
                if selected.is_empty() {
                    selected.extend(previous);
                }
                if !selected.remove(&id) {
                    selected.insert(id);
                }
            });
            return;
        }
        let store = self.store.read(cx);
        if store.mark_count() != 0 && !store.checked.contains(&id) {
            self.clear_marks(cx);
        }
        if event.click_count() == 2 {
            self.open_row(id, win, cx);
            return;
        }
        if !self.sidebar && self.page != Page::Summary {
            // Drop all credentials from the previous editor, including storage keys.
            self.fill_editor(None, win, cx);
        }
        self.page = Page::Summary;
        self.point_to(id, cx);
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
        let store = self.store.read(cx);
        if store.busy {
            return;
        }
        let mut requests = Vec::new();
        for profile in self.launch_profiles(single, store) {
            if let Some(reason) = profile.disabled_reason() {
                self.error = Some(reason);
                cx.notify();
                return;
            }
            let mode = mode.unwrap_or_else(|| profile.list_action(&store.data.defaults));
            if mode != Mode::Files && profile.storage.is_some() {
                self.error = Some("server.selection.files_only");
                cx.notify();
                return;
            }
            let mut request = Request::from_profile(profile, &store.data, anchor);
            // Row actions override the resolved mode for this attempt only.
            request.prefs.mode = Some(mode);
            if let Err(key) = request.prepare_plugins() {
                self.error = Some(key);
                cx.notify();
                return;
            }
            request.target = self.profile_destination(cx);
            request.follow_previous = !requests.is_empty();
            requests.push(request);
        }
        if requests.is_empty() {
            return;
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
        Button::new(key)
            .xsmall()
            .map(|button| {
                if single.is_some() {
                    button.icon(icon)
                } else if storage {
                    button.label(label("server.layout.files"))
                } else {
                    button.label(mode.short_label())
                }
            })
            .tooltip(hint.clone())
            .accessibility_label(hint)
            .disabled(self.store.read(cx).busy)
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
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .flex_wrap()
                    .child(counts(store.checked.len(), store.checked_groups.len()))
                    .child(div().flex_1())
                    .when(!storage && !store.checked.is_empty(), |d| {
                        d.child(
                            Button::new("server-batch")
                                .xsmall()
                                .label(label("server.edit.edit_many"))
                                .disabled(store.busy)
                                .on_click(cx.listener(|m, _, win, cx| m.open_batch(win, cx))),
                        )
                    }),
            )
            .when(!store.checked.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .items_center()
                        .child(
                            ButtonGroup::new("server-open-selected")
                                .when(!storage && channels.terminal, |g| {
                                    g.child(self.connect_button(
                                        "server-open-ssh",
                                        None,
                                        Mode::Terminal,
                                        false,
                                        cx,
                                    ))
                                })
                                .when(!storage && channels.both(), |g| {
                                    g.child(self.connect_button(
                                        "server-open-many",
                                        None,
                                        Mode::Both,
                                        false,
                                        cx,
                                    ))
                                })
                                .when(can_open_files, |g| {
                                    g.child(self.connect_button(
                                        "server-open-files",
                                        None,
                                        Mode::Files,
                                        storage,
                                        cx,
                                    ))
                                }),
                        )
                        .when(storage, |d| {
                            d.child(div().text_xs().child(label(if can_open_files {
                                "server.selection.files_only"
                            } else {
                                "plugins.unavailable"
                            })))
                        }),
                )
            })
            .into_any_element()
    }
}
