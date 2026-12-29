use super::*;
use crate::selection_tree::{self, Branch, Item as TreeItem};
use crate::sidebar_tree;
use gpui_kit::component::{
    menu::{ContextMenuExt, PopupMenuItem},
    tooltip::Tooltip,
};
use selection::Target;
mod context;
mod duplicate;
mod find;
mod folder_properties;
mod movement;
mod panel;
mod rename;
mod toolbar;
pub(super) use context::ServerContext;

enum Row<'a> {
    Group(&'a str, usize),
    Server(&'a Profile, usize),
}

impl Store {
    pub(super) fn set_manual_order(&mut self, manual: Vec<Target>) {
        self.manual = manual
            .into_iter()
            .enumerate()
            .map(|(i, target)| (target, i))
            .collect();
    }

    pub(super) fn finish_move(
        &mut self,
        manual: Vec<Target>,
        group: String,
        cx: &mut Context<Self>,
    ) {
        self.set_manual_order(manual);
        self.order = TreeOrder::Manual;
        if !group.is_empty() {
            self.expanded.insert(group);
        }
        self.save_tree(cx);
        cx.notify();
    }

    fn server_row_height(&self) -> Rems {
        rems(if self.show_details { 2.75 } else { 1.5 })
    }
}

fn matches_query(profile: &Profile, query: &str) -> bool {
    query.is_empty()
        || [
            &profile.name,
            &profile.host,
            profile.prefs.description.as_deref().unwrap_or_default(),
            &profile.user,
            &profile.group,
            &profile.caption(),
        ]
        .into_iter()
        .any(|field| field.to_lowercase().contains(query))
}

pub(super) fn group_contains(group: &str, path: &str) -> bool {
    path == group
        || path
            .strip_prefix(group)
            .is_some_and(|tail| tail.starts_with('/'))
}

struct Marks {
    ids: Vec<u64>,
    groups: Vec<String>,
}

impl Marks {
    fn state(&self, store: &Store) -> (usize, usize) {
        let profiles = self
            .ids
            .iter()
            .filter(|id| store.checked.contains(id))
            .count();
        let groups = self
            .groups
            .iter()
            .filter(|g| store.checked_groups.contains(*g))
            .count();
        (profiles + groups, self.ids.len() + self.groups.len())
    }
}

impl Manager {
    fn open_profile(&mut self, profile: Option<u64>, win: &mut Window, cx: &mut Context<Self>) {
        if profile.is_none()
            && self.filter == Filter::All
            && let Some(selection::Target::Group(path)) = self.visible_target(cx)
        {
            self.open_profile_in(path, win, cx);
        } else {
            self.open_editor(profile, Page::Account, win, cx);
        }
    }

    fn group_dialog(&mut self, group: Option<String>, win: &mut Window, cx: &mut Context<Self>) {
        let value = group.clone().unwrap_or_default();
        self.edit_group_path(group, value, win, cx);
    }

    fn new_group_in(&mut self, parent: &str, win: &mut Window, cx: &mut Context<Self>) {
        self.edit_group_path(None, movement::join(parent, ""), win, cx);
    }

    fn edit_group_path(
        &mut self,
        group: Option<String>,
        value: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = cx.new(|cx| {
            let mut field = InputState::new(win, cx);
            field.set_value(value, win, cx);
            field
        });
        let owner = cx.weak_entity();
        let title = if group.is_some() {
            "server.groups.rename"
        } else {
            "server.groups.new"
        };
        let focus = field.clone();
        win.on_next_frame(move |win, cx| focus.update(cx, |f, cx| f.focus(win, cx)));
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let field = field.clone();
            let owner = owner.clone();
            let group = group.clone();
            dialog
                .confirm()
                .title(label(title))
                .footer(buttons("common.apply"))
                .child(label("server.groups.hint"))
                .child(Input::new(&field).id("server-group-name"))
                .on_ok(move |_, win, cx| {
                    let name = text(&field, cx);
                    let _ = owner.update(cx, |m, cx| {
                        let mut next = m.store.read(cx).data.clone();
                        let result = if let Some(old) = &group {
                            next.rename_group(old, &name)
                        } else if name.is_empty() || next.groups.contains(&name) {
                            Err("server.groups.error")
                        } else {
                            next.ensure_group(&name)
                        };
                        match result {
                            Ok(()) => m.persist(next, m.selected, win, cx),
                            Err(key) => {
                                m.error = Some(key);
                                cx.notify();
                            }
                        }
                    });
                    true
                })
        });
    }

    fn profile_row(&self, profile: &Profile, branch: Branch, cx: &Context<Self>) -> AnyElement {
        let id = profile.id;
        let caption = if let Some(description) = &profile.prefs.description {
            format!("{description} · {}", profile.caption())
        } else {
            profile.caption()
        };
        let show_transfers = self.store.read(cx).show_transfers;
        let progress = self.owner.upgrade().and_then(|owner| {
            let w = owner.read(cx);
            // A disconnected tab can coexist with a newer working connection.
            let mut disconnected = None;
            for s in w.files.values() {
                if !show_transfers && !s.terminal_tab {
                    continue;
                }
                if let Some(attempt) = &s.attempt {
                    let a = attempt.read(cx);
                    if a.profile() == Some(id) {
                        return Some(a.status());
                    }
                    continue;
                }
                if let Some(session) = s.session.as_ref().filter(|s| s.profile == Some(id)) {
                    if session.disconnected() {
                        disconnected = Some((session, &s.pane));
                        continue;
                    }
                    return Some(session.status(s.pane.read(cx)));
                }
            }
            disconnected.map(|(session, pane)| session.status(pane.read(cx)))
        });
        let name = if profile.favorite {
            format!("★ {}", profile.name)
        } else {
            profile.name.clone()
        };
        let store = self.store.read(cx);
        let checked = store.checked.contains(&id);
        let selected = self.tree_cursor(cx) == Some(id)
            && (store.mark_count() == 0 || (checked && store.mark_count() == 1));
        let reason = profile.disabled_reason();
        let unavailable = reason.is_some();
        let storage = profile.storage.is_some();
        let show_hint = (unavailable || !storage || progress.is_some() || store.show_details)
            && self.server_context.drag.is_none()
            && self.server_context.popup.is_none();
        let primary = profile.list_action(&store.data.defaults);
        let mut hint = match reason {
            Some(key) => format!("{} · {}", profile.name, label(key)),
            None if storage => profile.name.clone(),
            None => format!(
                "{} · {} / {} - {}",
                profile.name,
                label("server.connection.double_click"),
                itinavis::shortcut("Enter"),
                primary.list_label()
            ),
        };
        if store.show_details {
            hint.push_str(" · ");
            hint.push_str(&caption);
        }
        if let Some(status) = &progress {
            hint.push_str(" · ");
            hint.push_str(status);
        }
        let manager = cx.weak_entity();
        let checkbox = store.show_checks.then(|| {
            Checkbox::new(("check-server", id as usize))
                .accessibility_label(profile.name.clone())
                .disabled(unavailable)
                .checked(checked)
                .on_change(cx.listener(move |m, v, _, cx| {
                    m.check(cx, |marked| {
                        if *v {
                            marked.insert(id);
                        } else {
                            marked.remove(&id);
                        }
                    });
                }))
        });
        let edit = self.rename_input(&Target::Profile(id), cx);
        let editing = edit.is_some();
        let name_field = edit.unwrap_or_else(|| {
            div()
                .id(("server-name", id as usize))
                .test_support()
                .min_w_0()
                .truncate()
                .child(name)
                .when(selected, |d| {
                    d.on_click(cx.listener(move |m, e, win, cx| {
                        m.schedule_rename(Target::Profile(id), e, win, cx)
                    }))
                })
                .into_any_element()
        });
        selection_tree::row(selected || checked, checkbox, cx)
            .id(("server-row", id as usize))
            .when(!editing, |row| {
                self.row_drop_target(row, Target::Profile(id), cx)
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |m, _, _, cx| {
                    m.start_context_selection(id, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_move(cx.listener(move |m, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Right) {
                    m.extend_context_selection(id, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |m, e: &MouseUpEvent, win, cx| {
                    m.extend_context_selection(id, cx);
                    m.open_server_menu(e.position, win, cx);
                    cx.stop_propagation();
                }),
            )
            .test_support()
            .on_key_down(cx.listener(move |m, event: &KeyDownEvent, win, cx| {
                if m.server_context.rename.is_none() && event.keystroke.key == "delete" {
                    m.remove_current(win, cx);
                    cx.stop_propagation();
                }
            }))
            .map(|d| {
                itinavis_ui_components::motion::hover_fill(
                    d,
                    (!(selected || checked)).then_some(cx.theme().list_hover),
                )
            })
            .child(
                branch
                    .item(
                        TreeItem::Server,
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(name_field)
                                    .when_some(progress, |d, status| {
                                        d.child(
                                            div()
                                                .max_w(relative(0.5))
                                                .flex_shrink_0()
                                                .truncate()
                                                .text_color(cx.theme().link)
                                                .child(status),
                                        )
                                    }),
                            )
                            .when(store.show_details, |d| {
                                d.child(
                                    div()
                                        .id(("server-caption", id as usize))
                                        .test_support()
                                        .truncate()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(caption),
                                )
                            }),
                        cx,
                    )
                    .id(("server", id as usize))
                    .test_support()
                    .when(!editing, |row| {
                        self.server_drag_source(row, Target::Profile(id), None, cx)
                    })
                    .role(Role::Button)
                    .aria_label(hint.clone())
                    .when(show_hint, |d| {
                        d.tooltip(move |win, cx| Tooltip::new(hint.clone()).build(win, cx))
                    })
                    .when(unavailable, |d| d.text_color(cx.theme().muted_foreground))
                    .aria_selected(selected || checked)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .rounded_sm()
                    .h(store.server_row_height())
                    .on_click(
                        cx.listener(move |m, event, win, cx| m.select_server(id, event, win, cx)),
                    )
                    .on_key_down(cx.listener(move |m, event: &KeyDownEvent, win, cx| {
                        if m.server_context.rename.is_some() {
                            return;
                        }
                        match event.keystroke.key.as_str() {
                            "enter" if !event.keystroke.modifiers.alt => {
                                m.open_row(id, win, cx);
                            }
                            "f2" => m.rename_row(Target::Profile(id), win, cx),
                            "space" if !unavailable => {
                                m.check(cx, |marked| {
                                    if !marked.remove(&id) {
                                        marked.insert(id);
                                    }
                                });
                            }
                            "a" if event.keystroke.modifiers.control
                                || event.keystroke.modifiers.platform =>
                            {
                                m.check_matching(cx);
                            }
                            _ => return,
                        }
                        cx.stop_propagation();
                    })),
            )
            .when(!unavailable, |d| d.child(self.launch_buttons(profile, cx)))
            .context_menu(move |menu, win, cx| Self::server_menu(menu, &manager, id, win, cx))
            .into_any_element()
    }

    fn access_group(&mut self, path: &str, cx: &mut Context<Self>) {
        let expandable = text(&self.search, cx).is_empty();
        if !expandable && !self.collapsed_search_groups.remove(path) {
            self.collapsed_search_groups.insert(path.to_owned());
        }
        self.selected = None;
        self.store.update(cx, |s, cx| {
            s.cursor = None;
            s.group_cursor = Some(path.to_owned());
            if !s.show_checks {
                s.checked.clear();
                s.checked_groups.clear();
            }
            if expandable {
                if !s.expanded.remove(path) {
                    s.expanded.insert(path.to_owned());
                }
                s.save_tree(cx);
            }
            cx.notify();
        });
        cx.notify();
    }

    fn set_group_marks(&self, path: &str, on: bool, cx: &mut Context<Self>) {
        let marks = Self::matching_branch(
            &self.store.read(cx).data,
            &text(&self.search, cx).to_lowercase(),
            Some(path),
        );
        self.set_marks(marks, on, cx);
    }

    fn group_row(
        &self,
        group: &str,
        branch: Branch,
        query: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let store = self.store.read(cx);
        let selected = store.mark_count() == 0 && store.group_cursor.as_deref() == Some(group);
        let closed = self.group_closed(group, query, store);
        let marks = Self::matching_branch(&store.data, query, Some(group));
        let (marked, total) = marks.state(store);
        let checked = marked > 0 && marked == total;
        let name = group.rsplit('/').next().unwrap_or(group);
        let owner = cx.weak_entity();
        let path = SharedString::from(group.to_owned());
        let tick = path.clone();
        let click = path.clone();
        let key = path.clone();
        let checkbox = store.show_checks.then(|| {
            Checkbox::new(SharedString::from(format!("group-check-{group}")))
                .accessibility_label(group.to_owned())
                .disabled(total == 0)
                .checked(checked)
                .mixed(marked > 0 && !checked)
                .on_change(cx.listener(move |m, v, _, cx| m.set_group_marks(&tick, *v, cx)))
        });
        let edit = self.rename_input(&Target::Group(group.to_owned()), cx);
        let editing = edit.is_some();
        let label_field = edit.unwrap_or_else(|| {
            let path = path.clone();
            div()
                .flex()
                .child(
                    div()
                        .id(SharedString::from(format!("server-group-name-{group}")))
                        .test_support()
                        .truncate()
                        .child(name.to_owned())
                        .when(selected, |d| {
                            d.on_click(cx.listener(move |m, e: &ClickEvent, win, cx| {
                                if e.modifiers() == Modifiers::default() && e.click_count() == 1 {
                                    m.schedule_rename(Target::Group(path.to_string()), e, win, cx);
                                    cx.stop_propagation();
                                }
                            }))
                        }),
                )
                .into_any_element()
        });
        selection_tree::row(selected || checked, checkbox, cx)
            .id(SharedString::from(format!("server-group-row-{group}")))
            .when(!editing, |row| {
                let target = Target::Group(group.to_owned());
                let row = self.server_drag_source(row, target.clone(), None, cx);
                self.row_drop_target(row, target, cx)
            })
            .map(|d| {
                itinavis_ui_components::motion::hover_fill(
                    d,
                    (!(selected || checked)).then_some(cx.theme().list_hover),
                )
            })
            .on_key_down(cx.listener(move |m, event: &KeyDownEvent, win, cx| {
                if m.server_context.rename.is_some() {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "delete" => m.remove_current(win, cx),
                    "f2" => m.rename_row(Target::Group(key.to_string()), win, cx),
                    "a" if event.keystroke.modifiers.control
                        || event.keystroke.modifiers.platform =>
                    {
                        m.check_matching(cx)
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                branch
                    .item(TreeItem::Folder { expanded: !closed }, label_field, cx)
                    .id(SharedString::from(format!("server-group-{group}")))
                    .h(store.server_row_height())
                    .test_support()
                    .role(Role::TreeItem)
                    .aria_label(group.to_owned())
                    .aria_expanded(!closed)
                    .aria_selected(selected || checked)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .on_key_down(cx.listener({
                        let key = path.clone();
                        move |m, event: &KeyDownEvent, _, cx| {
                            if m.server_context.rename.is_some() {
                                return;
                            }
                            match event.keystroke.key.as_str() {
                                "enter" if !event.keystroke.modifiers.alt => {
                                    m.access_group(&key, cx)
                                }
                                "space" => m.set_group_marks(&key, !checked, cx),
                                _ => return,
                            }
                            cx.stop_propagation();
                        }
                    }))
                    .on_click(cx.listener(move |m, event: &ClickEvent, _, cx| {
                        let modifiers = event.modifiers();
                        if modifiers.shift {
                            m.select_range(
                                selection::Target::Group(click.to_string()),
                                modifiers.control || modifiers.platform,
                                cx,
                            );
                        } else if modifiers.control || modifiers.platform {
                            m.set_group_marks(&click, !checked, cx);
                        } else {
                            m.access_group(&click, cx);
                        }
                    })),
            )
            .context_menu(move |menu, win, cx| {
                let Some(manager) = owner.upgrade() else {
                    return menu;
                };
                let store = manager.read(cx).store.read(cx);
                let busy = store.busy || store.path.is_none();
                let has_contents = store
                    .data
                    .profiles
                    .iter()
                    .any(|p| group_contains(&path, &p.group))
                    || store
                        .data
                        .groups
                        .iter()
                        .any(|g| g != path.as_ref() && group_contains(&path, g));
                let menu = Self::folder_actions(
                    menu.scrollable(true)
                        .max_h(win.viewport_size().height * 0.9),
                    &owner,
                    &path,
                    busy,
                    cx,
                )
                .separator();
                let menu = Self::tree_menu(menu, &owner, win, cx);
                let rename = owner.clone();
                let group = path.clone();
                let menu = menu.item(
                    PopupMenuItem::new(label("server.groups.rename"))
                        .icon(assets::IconName::TextCursorInput)
                        .disabled(busy)
                        .on_click(move |_, win, cx| {
                            let _ = rename.update(cx, |m, cx| {
                                m.group_dialog(Some(group.to_string()), win, cx)
                            });
                        }),
                );
                let remove = owner.clone();
                let group = path.clone();
                let mut menu = menu.separator().item(
                    PopupMenuItem::new(label(if has_contents {
                        "server.selection.remove_subtree"
                    } else {
                        "server.selection.remove_group"
                    }))
                    .icon(assets::IconName::Trash)
                    .disabled(busy)
                    .on_click(move |_, win, cx| {
                        let _ =
                            remove.update(cx, |m, cx| m.remove_group(group.to_string(), win, cx));
                    }),
                );
                let store = manager.read(cx).store.read(cx);
                if store.checked_groups.contains(path.as_ref()) && store.mark_count() > 1 {
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(format!(
                            "{} ({})",
                            label("server.edit.remove_many"),
                            store.mark_count()
                        ))
                        .icon(assets::IconName::Trash)
                        .disabled(busy)
                        .on_click(move |_, win, cx| {
                            let _ = owner.update(cx, |m, cx| m.remove_profiles(None, win, cx));
                        }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    fn group_closed(&self, path: &str, query: &str, store: &Store) -> bool {
        if query.is_empty() {
            !store.expanded.contains(path)
        } else {
            self.collapsed_search_groups.contains(path)
        }
    }

    fn branches<'a>(
        &self,
        group: &str,
        depth: usize,
        query: &str,
        expand_all: bool,
        rows: &mut Vec<Row<'a>>,
        store: &'a Store,
    ) {
        let data = &store.data;
        let mut children = Vec::new();
        for path in data
            .groups
            .iter()
            .filter(|path| movement::parent(path) == group)
        {
            if !query.is_empty()
                && !data
                    .groups
                    .iter()
                    .any(|g| group_contains(path, g) && g.to_lowercase().contains(query))
                && !data
                    .profiles
                    .iter()
                    .any(|p| group_contains(path, &p.group) && matches_query(p, query))
            {
                continue;
            }
            children.push(Row::Group(path, depth));
        }
        children.extend(
            data.profiles
                .iter()
                .filter(|p| p.group == group && matches_query(p, query))
                .map(|p| Row::Server(p, depth)),
        );
        store.sort_children(&mut children);
        for child in children {
            let open = match child {
                Row::Group(path, _) if expand_all || !self.group_closed(path, query, store) => {
                    Some(path)
                }
                _ => None,
            };
            rows.push(child);
            if let Some(path) = open {
                self.branches(path, depth + 1, query, expand_all, rows, store);
            }
        }
    }

    fn catalog_rows<'a>(&self, query: &str, store: &'a Store) -> Vec<Row<'a>> {
        let data = &store.data;
        let mut rows = Vec::new();
        match self.filter {
            Filter::All => self.branches("", 0, query, false, &mut rows, store),
            Filter::Favorites => {
                let mut favorites = data
                    .profiles
                    .iter()
                    .filter(|p| p.favorite && matches_query(p, query))
                    .collect::<Vec<_>>();
                if store.order != TreeOrder::Manual {
                    favorites.sort_by(|a, b| store.order.compare(&a.name, &b.name));
                } else {
                    favorites.sort_by_cached_key(|p| {
                        store
                            .manual
                            .get(&Target::Profile(p.id))
                            .copied()
                            .unwrap_or(usize::MAX)
                    });
                }
                rows.extend(favorites.into_iter().map(|p| Row::Server(p, 0)));
            }
            Filter::Recent => rows.extend(
                data.recent
                    .iter()
                    .filter_map(|&id| data.profile(id))
                    .filter(|p| matches_query(p, query))
                    .map(|p| Row::Server(p, 0)),
            ),
            Filter::Live => {}
        }
        rows
    }

    pub(super) fn launch_profiles<'a>(
        &self,
        single: Option<u64>,
        store: &'a Store,
    ) -> Vec<&'a Profile> {
        if let Some(id) = single {
            return store.data.profile(id).into_iter().collect();
        }
        // Include checked children of collapsed folders. A filtered view can
        // also have checked rows outside it, which follow in folder order.
        let mut rows = match self.filter {
            Filter::Favorites | Filter::Recent => self.catalog_rows("", store),
            _ => Vec::new(),
        };
        let mut remaining = store.checked.clone();
        self.branches("", 0, "", true, &mut rows, store);
        rows.into_iter()
            .filter_map(|row| match row {
                Row::Server(profile, _) if remaining.remove(&profile.id) => Some(profile),
                _ => None,
            })
            .collect()
    }

    pub(super) fn visible_servers(&self, cx: &App) -> Vec<u64> {
        let query = text(&self.search, cx).to_lowercase();
        self.catalog_rows(&query, self.store.read(cx))
            .into_iter()
            .filter_map(|row| match row {
                Row::Server(p, _) if !p.unavailable() => Some(p.id),
                _ => None,
            })
            .collect()
    }

    pub(super) fn select_range(
        &self,
        end: selection::Target,
        extend: bool,
        cx: &mut Context<Self>,
    ) {
        use selection::Target;
        let query = text(&self.search, cx).to_lowercase();
        let store = self.store.read(cx);
        let rows = self.catalog_rows(&query, store);
        let Some(last) = rows.iter().position(|row| match (row, &end) {
            (Row::Group(path, _), Target::Group(group)) => *path == group,
            (Row::Server(p, _), Target::Profile(id)) => p.id == *id && !p.unavailable(),
            _ => false,
        }) else {
            return;
        };
        let first = rows
            .iter()
            .position(|row| match row {
                Row::Group(path, _) => store.group_cursor.as_deref() == Some(*path),
                Row::Server(p, _) => store.cursor == Some(p.id) && !p.unavailable(),
            })
            .unwrap_or(last);
        // A server-to-server range must never include collapsed siblings.
        // A group endpoint explicitly selects matching branches just like its checkbox.
        let groups = matches!(rows[first], Row::Group(..)) || matches!(rows[last], Row::Group(..));
        let mut marks = Marks {
            ids: Vec::new(),
            groups: Vec::new(),
        };
        for row in &rows[first.min(last)..=first.max(last)] {
            match row {
                Row::Group(path, _) if groups => {
                    if self.group_closed(path, &query, store) {
                        let part = Self::matching_branch(&store.data, &query, Some(path));
                        marks.ids.extend(part.ids);
                        marks.groups.extend(part.groups);
                    } else if query.is_empty() || path.to_lowercase().contains(&query) {
                        // Open branches contribute only the rows inside the range.
                        // prune_marks removes parents of any unselected children.
                        marks.groups.push(path.to_string());
                    }
                }
                Row::Server(p, _) if !p.unavailable() => marks.ids.push(p.id),
                _ => {}
            }
        }
        if !extend {
            self.store.update(cx, |store, _| {
                store.checked.clear();
                store.checked_groups.clear();
            });
        }
        self.set_marks(marks, true, cx);
    }

    // Ctrl-click may change the marks without moving the range anchor.
    // A single-item action must never act on an unmarked anchor.
    fn single_target(&self, cx: &App) -> Option<Target> {
        let store = self.store.read(cx);
        if store.mark_count() == 0 {
            return self.visible_target(cx);
        }
        if let Some(first) = store.checked_groups.iter().next() {
            return (store
                .checked_groups
                .iter()
                .all(|g| group_contains(first, g))
                && store.checked.iter().all(|&id| {
                    store
                        .data
                        .profile(id)
                        .is_some_and(|p| group_contains(first, &p.group))
                }))
            .then(|| Target::Group(first.clone()));
        }
        (store.checked.len() == 1).then(|| Target::Profile(*store.checked.first().unwrap()))
    }

    pub(super) fn visible_target(&self, cx: &App) -> Option<selection::Target> {
        let store = self.store.read(cx);
        if store.cursor.is_none() && store.group_cursor.is_none() {
            return None;
        }
        let query = text(&self.search, cx).to_lowercase();
        self.catalog_rows(&query, store)
            .into_iter()
            .find_map(|row| match row {
                Row::Group(path, _) if store.group_cursor.as_deref() == Some(path) => {
                    Some(selection::Target::Group(path.to_owned()))
                }
                Row::Server(profile, _) if store.cursor == Some(profile.id) => {
                    Some(selection::Target::Profile(profile.id))
                }
                _ => None,
            })
    }

    // Only a matching folder name can select the folder itself. A matching
    // profile alone never implies deletion of its parent or its siblings.
    fn matching_branch(data: &Catalog, query: &str, branch: Option<&str>) -> Marks {
        let includes = |path: &str| branch.is_none_or(|parent| group_contains(parent, path));
        let mut ids = Vec::new();
        let mut protected = BTreeSet::new();
        for profile in data.profiles.iter().filter(|p| includes(&p.group)) {
            if profile.unavailable() {
                // Disabled profiles cannot be marked. Their parents cannot be
                // removed via Select all, so exclude them from the count too.
                let mut path = profile.group.as_str();
                while !path.is_empty() && protected.insert(path) {
                    path = path.rsplit_once('/').map_or("", |(parent, _)| parent);
                }
            } else if matches_query(profile, query) {
                ids.push(profile.id);
            }
        }
        let groups = data
            .groups
            .iter()
            .filter(|g| {
                includes(g)
                    && !protected.contains(g.as_str())
                    && (query.is_empty() || g.to_lowercase().contains(query))
            })
            .cloned()
            .collect();
        Marks { ids, groups }
    }

    fn matching(&self, cx: &App) -> Marks {
        if self.filter != Filter::All {
            return Marks {
                ids: self.visible_servers(cx),
                groups: Vec::new(),
            };
        }
        let query = text(&self.search, cx).to_lowercase();
        Self::matching_branch(&self.store.read(cx).data, &query, None)
    }

    fn matching_state(&self, cx: &App) -> (usize, usize) {
        self.matching(cx).state(self.store.read(cx))
    }

    fn set_marks(&self, marks: Marks, on: bool, cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| {
            if on {
                store.checked.extend(marks.ids);
                store.checked_groups.extend(marks.groups);
            } else {
                for id in marks.ids {
                    store.checked.remove(&id);
                }
                for group in marks.groups {
                    store.checked_groups.remove(&group);
                }
            }
            store.prune_marks();
            store.clear_empty_cursor();
            cx.notify();
        });
        cx.notify();
    }

    fn set_matching(&self, on: bool, cx: &mut Context<Self>) {
        self.set_marks(self.matching(cx), on, cx);
    }

    fn check_matching(&self, cx: &mut Context<Self>) {
        self.set_matching(true, cx);
    }

    pub(super) fn clear_marks(&self, cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| {
            store.checked.clear();
            store.checked_groups.clear();
            store.clear_empty_cursor();
            cx.notify();
        });
        cx.notify();
    }

    fn rows(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let query = text(&self.search, cx).to_lowercase();
        let data = &self.store.read(cx).data;
        match self.filter {
            Filter::All | Filter::Favorites | Filter::Recent => {
                let visible = self.catalog_rows(&query, self.store.read(cx));
                let branches = selection_tree::branches(visible.iter().map(|row| match row {
                    Row::Group(_, depth) | Row::Server(_, depth) => *depth,
                }));
                rows.extend(
                    visible
                        .into_iter()
                        .zip(branches)
                        .map(|(row, branch)| match row {
                            Row::Group(path, _) => self.group_row(path, branch, &query, cx),
                            Row::Server(profile, _) => self.profile_row(profile, branch, cx),
                        }),
                );
            }
            Filter::Live => {
                let Some(owner) = self.owner.upgrade() else {
                    return rows;
                };
                let w = owner.read(cx);
                let mut seen = BTreeSet::new();
                let show_transfers = self.store.read(cx).show_transfers;
                for (&id, slot) in &w.files {
                    if !show_transfers && !slot.terminal_tab {
                        continue;
                    }
                    if let Some(attempt) = &slot.attempt {
                        let title = attempt.read(cx).title();
                        if title.to_lowercase().contains(&query) {
                            rows.push(
                                Button::new(("server-attempt", id))
                                    .small()
                                    .ghost()
                                    .label(title)
                                    .on_click(cx.listener(move |m, _, win, cx| {
                                        if !m.sidebar {
                                            win.close_dialog(cx);
                                        }
                                        let _ = m.owner.update(cx, |w, cx| {
                                            w.dismiss_servers(win, cx);
                                            w.select_tab(id, win, cx);
                                        });
                                    }))
                                    .into_any_element(),
                            );
                        }
                        continue;
                    }
                    let Some(session) = &slot.session else {
                        continue;
                    };
                    let profile = session.profile.and_then(|id| data.profile(id));
                    if !session.title.to_lowercase().contains(&query)
                        && !profile.is_some_and(|p| matches_query(p, &query))
                    {
                        continue;
                    }
                    if seen.insert(Arc::as_ptr(session)) {
                        let name = profile.map_or_else(
                            || session.title.clone(),
                            |p| format!("{} · {}", p.name, session.title),
                        );
                        rows.push(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{name} · #{}", id + 1))
                                .into_any_element(),
                        );
                        let status = session.status(slot.pane.read(cx));
                        let report = session.report(&status);
                        let credential = session.diagnostics.credential.clone();
                        rows.push(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_1()
                                .child(
                                    Button::new(("session-status", id))
                                        .xsmall()
                                        .ghost()
                                        .label(status)
                                        .tooltip(format!("{} · {report}", label("common.copy")))
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                report.clone(),
                                            ))
                                        }),
                                )
                                .when(session.diagnostics.unavailable.is_some(), |d| {
                                    let terminal = session.files.get().is_some();
                                    d.child(
                                        Button::new(("session-retry", id))
                                            .xsmall()
                                            .label(label("drives.retry"))
                                            .on_click(cx.listener(move |m, _, win, cx| {
                                                if !m.sidebar {
                                                    win.close_dialog(cx);
                                                }
                                                let _ = m.owner.update(cx, |w, cx| {
                                                    w.dismiss_servers(win, cx);
                                                    w.open_channel(id, terminal, None, win, cx);
                                                });
                                            })),
                                    )
                                })
                                .when_some(credential, |d, key| {
                                    d.child(
                                        Button::new(("forget-session", id))
                                            .xsmall()
                                            .label(label("vault.remove"))
                                            .tooltip(label("ssh.credentials.forget"))
                                            .on_click(cx.listener(move |m, _, win, cx| {
                                                m.forget_login(key.clone(), win, cx);
                                            })),
                                    )
                                })
                                .into_any_element(),
                        );
                        for (&tab, other) in w.files.iter().filter(|(_, slot)| {
                            (show_transfers || slot.terminal_tab) && slot.belongs_to(session)
                        }) {
                            let name = if other.terminal_tab {
                                label("server.layout.terminal")
                            } else {
                                other
                                    .pane
                                    .read(cx)
                                    .folder()
                                    .path
                                    .to_string_lossy()
                                    .replace('\\', "/")
                            };
                            rows.push(
                                Button::new(("server-live", tab))
                                    .small()
                                    .ghost()
                                    .label(format!("{} · {}", tab + 1, name))
                                    .on_click(cx.listener(move |m, _, win, cx| {
                                        if !m.sidebar {
                                            win.close_dialog(cx);
                                        }
                                        let _ = m.owner.update(cx, |w, cx| {
                                            w.dismiss_servers(win, cx);
                                            w.select_tab(tab, win, cx);
                                        });
                                    }))
                                    .into_any_element(),
                            );
                        }
                    }
                }
            }
        }
        rows
    }

    pub(super) fn tree(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        let narrow = self.sidebar
            && self
                .owner
                .upgrade()
                .is_some_and(|w| w.read(cx).narrow_sidebar(win));
        let rows = self.rows(cx);
        let owner = cx.weak_entity();
        let store = self.store.read(cx);
        let live = self.filter == Filter::Live;
        let empty = if store.path.is_none() && store.busy {
            "status.loading"
        } else if !text(&self.search, cx).is_empty() {
            "server.catalog.empty"
        } else {
            match self.filter {
                Filter::All => "server.catalog.first",
                Filter::Favorites => "server.catalog.no_favorites",
                Filter::Recent => "server.catalog.no_recent",
                Filter::Live => "server.catalog.no_live",
            }
        };
        div()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_1()
            .flex_col()
            .gap_1()
            .text_xs()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|m, _, _, _| m.server_context.pending_rename = None),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|m, _, _, _| m.server_context.pending_rename = None),
            )
            .track_focus(&self.tree_focus)
            .capture_action(
                cx.listener(|m, _: &gpui_kit::component::input::Search, win, cx| {
                    if m.search.focus_handle(cx).is_focused(win) {
                        m.find_dialog(win, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .on_key_down(cx.listener(|m, e: &KeyDownEvent, win, cx| {
                let mods = e.keystroke.modifiers;
                let primary = mods.control || mods.platform;
                if m.server_context.rename.is_some() {
                    return;
                }
                if let Some(item) = menus::Item::connection_shortcut(&e.keystroke) {
                    m.connection_button().open(&m.owner, item, win, cx);
                    win.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                match e.keystroke.key.as_str() {
                    "i" if mods.alt && !primary && !mods.shift => m.select_search(win, cx),
                    "f" if primary && !mods.shift && !mods.alt => m.find_dialog(win, cx),
                    "f3" if mods == Modifiers::default() => m.find_next(win, cx),
                    "f5" if primary && !mods.shift && !mods.alt => m.refresh_profiles(win, cx),
                    _ if m.search.focus_handle(cx).is_focused(win) => {
                        return;
                    }
                    "enter" if mods == Modifiers::default() && m.tree_focus.is_focused(win) => {
                        match m.visible_target(cx) {
                            Some(Target::Profile(id)) => m.open_row(id, win, cx),
                            Some(Target::Group(path)) => m.access_group(&path, cx),
                            _ => return,
                        }
                    }
                    "delete" if mods == Modifiers::default() && m.tree_focus.is_focused(win) => {
                        m.remove_current(win, cx)
                    }
                    "f2" if mods == Modifiers::default() => {
                        if let Some(target) = m.single_target(cx) {
                            m.rename_row(target, win, cx)
                        }
                    }
                    "c" if primary && mods.shift && !mods.alt => m.copy_path(None, cx),
                    "c" | "x" if primary && !mods.shift && !mods.alt => {
                        m.copy_selection(None, e.keystroke.key == "x", cx)
                    }
                    "v" if primary && !mods.shift && !mods.alt => {
                        m.paste(&m.current_group(cx), win, cx)
                    }
                    "enter" if mods.alt && !primary && !mods.shift => m.properties(win, cx),
                    "a" if mods.alt && !primary && !mods.shift => m.order(TreeOrder::Manual, cx),
                    "n" if mods.alt && !primary && !mods.shift => m.open_profile(None, win, cx),
                    "f" if mods.alt && primary && !mods.shift => {
                        m.new_group_in(&m.current_group(cx), win, cx)
                    }
                    _ if m.connection_key(e, win, cx) => {}
                    "d" if primary && !mods.shift && !mods.alt => {
                        if let Some(Target::Profile(id)) = m.single_target(cx) {
                            m.duplicate_profile(id, win, cx)
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(self.heading(cx))
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("server-filter")
                            .flex_1()
                            .min_w_0()
                            .tooltip(|win, cx| {
                                Tooltip::new(format!(
                                    "{} · {}",
                                    label("server.catalog.search"),
                                    itinavis::shortcut("Alt+I")
                                ))
                                .build(win, cx)
                            })
                            .child(
                                Input::new(&self.search)
                                    .id("server-search")
                                    .cleanable(true)
                                    .small()
                                    .aria_label(label("server.catalog.search")),
                            ),
                    )
                    .when(!live, |d| d.child(self.find_button(cx))),
            )
            .child(self.view_options(narrow, cx))
            .when(!live, |d| {
                let compact = self.sidebar
                    && self
                        .owner
                        .upgrade()
                        .is_some_and(|w| w.read(cx).compact_selection(win));
                d.child(self.selection_bar(narrow, compact, cx))
                    .child(self.selection_actions(cx))
            })
            .child(
                selection_tree::list(cx)
                    .id("ssh-profiles")
                    .track_scroll(&self.server_context.scroll)
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|m, e: &MouseUpEvent, win, cx| {
                            m.open_server_menu(e.position, win, cx);
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Right,
                        cx.listener(|m, _, _, _| m.server_context.drag = None),
                    )
                    .test_support()
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .when(live, |d| d.gap_1())
                    .when(rows.is_empty(), |d| {
                        d.child(
                            div()
                                .py_2()
                                .px_1()
                                .text_color(cx.theme().muted_foreground)
                                .child(label(empty)),
                        )
                    })
                    .children(rows)
                    .context_menu(move |menu, win, cx| {
                        Self::action_menu(menu, &owner, win, cx, true)
                    }),
            )
            .when_some(
                self.server_context.popup.as_ref(),
                |d, (position, menu, _)| {
                    d.child(deferred(
                        anchored()
                            .position(*position)
                            .snap_to_window_with_margin(px(6.))
                            .child(menu.clone()),
                    ))
                },
            )
            .into_any_element()
    }
}
