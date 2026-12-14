use super::*;
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};

enum Row<'a> {
    Group(&'a str, usize),
    Server(&'a Profile, usize),
}

fn matches_query(profile: &Profile, query: &str) -> bool {
    [
        &profile.name,
        &profile.host,
        &profile.user,
        &profile.group,
        &profile.caption(),
    ]
    .into_iter()
    .any(|field| field.to_lowercase().contains(query))
}

fn group_contains(group: &str, path: &str) -> bool {
    path == group
        || path
            .strip_prefix(group)
            .is_some_and(|tail| tail.starts_with('/'))
}

impl Manager {
    fn open_profile(&mut self, profile: Option<u64>, win: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar {
            let _ = self.owner.update(cx, |w, cx| {
                // Pass the same store directly. The sidebar is borrowed by this event.
                Self::dialog(
                    self.store.clone(),
                    Some(w.active),
                    profile,
                    w.active,
                    win,
                    cx,
                );
            });
        } else {
            self.choose(profile, win, cx);
        }
    }

    fn group_dialog(
        &self,
        group: Option<String>,
        remove: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field =
            cx.new(|cx| InputState::new(win, cx).default_value(group.clone().unwrap_or_default()));
        let owner = cx.weak_entity();
        let title = if remove {
            "server_group_delete"
        } else if group.is_some() {
            "server_group_rename"
        } else {
            "server_group_new"
        };
        if !remove {
            let focus = field.clone();
            win.on_next_frame(move |win, cx| focus.update(cx, |f, cx| f.focus(win, cx)));
        }
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let field = field.clone();
            let owner = owner.clone();
            let group = group.clone();
            dialog
                .confirm()
                .title(label(title))
                .button_props(buttons(if remove { "ssh_remove" } else { "apply" }))
                .when(remove, |d| d.description(group.clone().unwrap_or_default()))
                .when(!remove, |d| {
                    d.child(label("server_group_hint"))
                        .child(Input::new(&field).id("server-group-name"))
                })
                .on_ok(move |_, win, cx| {
                    let name = text(&field, cx);
                    let _ = owner.update(cx, |m, cx| {
                        let mut next = m.store.read(cx).data.clone();
                        let result = if let Some(old) = &group {
                            if remove {
                                if next.profiles.iter().any(|p| group_contains(old, &p.group))
                                    || next
                                        .groups
                                        .iter()
                                        .any(|p| p != old && group_contains(old, p))
                                {
                                    Err("server_group_not_empty")
                                } else {
                                    next.groups.retain(|p| p != old);
                                    Ok(())
                                }
                            } else {
                                next.rename_group(old, &name)
                            }
                        } else if name.is_empty() || next.groups.contains(&name) {
                            Err("server_group_error")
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

    fn reorder(&mut self, id: u64, up: bool, win: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.store.read(cx).data.clone();
        let Some(ix) = next.profiles.iter().position(|p| p.id == id) else {
            return;
        };
        let group = &next.profiles[ix].group;
        let other = if up {
            (0..ix).rev().find(|&i| &next.profiles[i].group == group)
        } else {
            (ix + 1..next.profiles.len()).find(|&i| &next.profiles[i].group == group)
        };
        if let Some(other) = other {
            next.profiles.swap(ix, other);
            next.alphabetic = false;
            self.persist(next, Some(id), win, cx);
        }
    }

    fn profile_row(&self, profile: &Profile, depth: usize, cx: &Context<Self>) -> AnyElement {
        let id = profile.id;
        let caption = profile.caption();
        let progress = self.owner.upgrade().and_then(|owner| {
            let w = owner.read(cx);
            w.files.values().find_map(|s| {
                if let Some(attempt) = &s.attempt {
                    let a = attempt.read(cx);
                    return (a.profile() == Some(id)).then(|| a.status());
                }
                s.session
                    .as_ref()
                    .filter(|s| s.profile == Some(id))
                    .map(|session| session.status())
            })
        });
        let name = if profile.favorite {
            format!("★ {}", profile.name)
        } else {
            profile.name.clone()
        };
        let selected = self.tree_cursor(cx) == Some(id);
        let checked = self.store.read(cx).checked.contains(&id);
        let unavailable = profile.unavailable();
        let storage = profile.storage.is_some();
        let manager = cx.weak_entity();
        let reorder = self.filter == Filter::All && !self.store.read(cx).data.alphabetic;
        div()
            .flex()
            .gap_1()
            .items_center()
            .min_w_0()
            .flex_shrink_0()
            .rounded_sm()
            .px_1()
            .when(checked, |d| d.bg(cx.theme().accent))
            .when(selected, |d| d.bg(cx.theme().list_active))
            .child(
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
                    })),
            )
            .child(
                div()
                    .id(("server", id as usize))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(profile.name.clone())
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex_1()
                    .min_w_0()
                    .rounded_sm()
                    .pl(rems(0.25 + depth.min(6) as f32 * 0.55))
                    .py_0p5()
                    .focus(|s| s.bg(cx.theme().list_active))
                    .hover(|s| s.bg(cx.theme().list_hover))
                    .child(div().truncate().child(name))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(caption),
                    )
                    .when_some(progress, |d, status| {
                        d.child(
                            div()
                                .text_xs()
                                .truncate()
                                .text_color(cx.theme().link)
                                .child(status),
                        )
                    })
                    .on_click(
                        cx.listener(move |m, event, win, cx| m.select_server(id, event, win, cx)),
                    )
                    .on_key_down(cx.listener(move |m, event: &KeyDownEvent, win, cx| {
                        match event.keystroke.key.as_str() {
                            "enter" => {
                                let mode = if storage { Mode::Files } else { Mode::Both };
                                m.open_servers(Some(id), mode, win, cx);
                            }
                            "f2" if !unavailable => m.open_profile(Some(id), win, cx),
                            "delete" => {
                                let target =
                                    (!m.store.read(cx).checked.contains(&id)).then_some(id);
                                m.remove_profiles(target, win, cx);
                            }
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
                    }))
                    .context_menu(move |menu, _, cx| {
                        let edit = manager.clone();
                        let mut menu = menu.item(
                            PopupMenuItem::new(label("ssh_edit"))
                                .disabled(unavailable)
                                .on_click(move |_, win, cx| {
                                    let _ =
                                        edit.update(cx, |m, cx| m.open_profile(Some(id), win, cx));
                                }),
                        );
                        if reorder {
                            for (up, key) in [(true, "bookmark_up"), (false, "bookmark_down")] {
                                let owner = manager.clone();
                                menu = menu.item(PopupMenuItem::new(label(key)).on_click(
                                    move |_, win, cx| {
                                        let _ =
                                            owner.update(cx, |m, cx| m.reorder(id, up, win, cx));
                                    },
                                ));
                            }
                        }
                        let Some(entity) = manager.upgrade() else {
                            return menu;
                        };
                        let store = entity.read(cx).store.read(cx);
                        let busy = store.busy || store.path.is_none();
                        let owner = manager.clone();
                        menu = menu.separator().item(
                            PopupMenuItem::new(label("ssh_remove"))
                                .icon(assets::IconName::Trash)
                                .disabled(busy)
                                .on_click(move |_, win, cx| {
                                    let _ = owner
                                        .update(cx, |m, cx| m.remove_profiles(Some(id), win, cx));
                                }),
                        );
                        if store.checked.contains(&id) && store.checked.len() > 1 {
                            let owner = manager.clone();
                            let caption = format!(
                                "{} ({})",
                                label("server_remove_many"),
                                store.checked.len()
                            );
                            menu = menu.item(PopupMenuItem::new(caption).disabled(busy).on_click(
                                move |_, win, cx| {
                                    let _ =
                                        owner.update(cx, |m, cx| m.remove_profiles(None, win, cx));
                                },
                            ));
                        }
                        menu
                    }),
            )
            .when(!profile.unavailable(), |d| {
                d.child(self.connect_button(
                    ("server-files", id as usize),
                    Some(id),
                    Mode::Files,
                    storage,
                    cx,
                ))
                .when(!storage, |d| {
                    d.child(self.connect_button(
                        ("server-ssh", id as usize),
                        Some(id),
                        Mode::Terminal,
                        false,
                        cx,
                    ))
                })
            })
            .into_any_element()
    }

    fn group_row(&self, group: &str, depth: usize, query: &str, cx: &Context<Self>) -> AnyElement {
        let key = group.to_string();
        let edit = key.clone();
        let closed = query.is_empty() && !self.store.read(cx).expanded.contains(group);
        let owner = cx.weak_entity();
        let members = self
            .store
            .read(cx)
            .data
            .profiles
            .iter()
            .filter(|p| {
                !p.unavailable() && group_contains(group, &p.group) && matches_query(p, query)
            })
            .map(|p| p.id)
            .collect::<Vec<_>>();
        let name = group.rsplit('/').next().unwrap();
        let checked = &self.store.read(cx).checked;
        let marked = members.iter().filter(|i| checked.contains(i)).count();
        div()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .flex_shrink_0()
            .px_1()
            .py_0p5()
            .rounded_sm()
            .when(marked > 0 && marked == members.len(), |d| {
                d.bg(cx.theme().accent)
            })
            .child(
                Checkbox::new(SharedString::from(format!("group-check-{group}")))
                    .accessibility_label(group.to_owned())
                    .disabled(members.is_empty())
                    .checked(!members.is_empty() && marked == members.len())
                    .mixed(marked > 0 && marked < members.len())
                    .on_change(cx.listener(move |m, v, _, cx| {
                        m.check(cx, |checked| {
                            for id in &members {
                                if *v {
                                    checked.insert(*id);
                                } else {
                                    checked.remove(id);
                                }
                            }
                        });
                    })),
            )
            .child(
                div()
                    .id(SharedString::from(format!("server-group-{group}")))
                    .pl(rems(0.25 + depth.min(6) as f32 * 0.55))
                    .test_support()
                    .cursor_pointer()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{} {name}", if closed { "▸" } else { "▾" }))
                    .on_click(cx.listener(move |m, _, _, cx| {
                        if !text(&m.search, cx).is_empty() {
                            return;
                        }
                        m.store.update(cx, |s, cx| {
                            if !s.expanded.remove(&key) {
                                s.expanded.insert(key.clone());
                            }
                            s.save_tree(cx);
                            cx.notify();
                        });
                        cx.notify();
                    })),
            )
            .when(!self.sidebar, |d| {
                d.child(
                    Button::new(SharedString::from(format!("group-menu-{group}")))
                        .xsmall()
                        .ghost()
                        .label("…")
                        .tooltip(label("server_group"))
                        .dropdown_menu(move |menu, _, _| {
                            let mut menu = menu;
                            for k in ["ssh_new", "server_group_rename", "server_group_delete"] {
                                let owner = owner.clone();
                                let group = edit.clone();
                                menu = menu.item(PopupMenuItem::new(label(k)).on_click(
                                    move |_, win, cx| {
                                        let _ = owner.update(cx, |m, cx| {
                                            if k == "ssh_new" {
                                                m.choose(None, win, cx);
                                                m.group.update(cx, |f, cx| {
                                                    f.set_value(group.clone(), win, cx)
                                                });
                                            } else {
                                                m.group_dialog(
                                                    Some(group.clone()),
                                                    k == "server_group_delete",
                                                    win,
                                                    cx,
                                                );
                                            }
                                        });
                                    },
                                ));
                            }
                            menu
                        }),
                )
            })
            .into_any_element()
    }

    fn branches<'a>(
        group: &str,
        depth: usize,
        query: &str,
        rows: &mut Vec<Row<'a>>,
        data: &'a Catalog,
        expanded: &BTreeSet<String>,
    ) {
        let mut groups = data
            .groups
            .iter()
            .filter(|g| g.rsplit_once('/').map_or("", |(parent, _)| parent) == group)
            .collect::<Vec<_>>();
        if data.alphabetic {
            groups.sort_by_cached_key(|g| g.to_lowercase());
        }
        for path in groups {
            if !query.is_empty()
                && !data
                    .profiles
                    .iter()
                    .any(|p| group_contains(path, &p.group) && matches_query(p, query))
            {
                continue;
            }
            rows.push(Row::Group(path, depth));
            if !query.is_empty() || expanded.contains(path) {
                Self::branches(path, depth + 1, query, rows, data, expanded);
            }
        }
        let mut profiles = data
            .profiles
            .iter()
            .filter(|p| p.group == group && matches_query(p, query))
            .collect::<Vec<_>>();
        if data.alphabetic {
            profiles.sort_by_cached_key(|p| p.name.to_lowercase());
        }
        rows.extend(profiles.into_iter().map(|p| Row::Server(p, depth)));
    }

    fn catalog_rows<'a>(
        &self,
        query: &str,
        data: &'a Catalog,
        expanded: &BTreeSet<String>,
    ) -> Vec<Row<'a>> {
        let mut rows = Vec::new();
        match self.filter {
            Filter::All => Self::branches("", 0, query, &mut rows, data, expanded),
            Filter::Favorites => {
                let mut favorites = data
                    .profiles
                    .iter()
                    .filter(|p| p.favorite && matches_query(p, query))
                    .collect::<Vec<_>>();
                if data.alphabetic {
                    favorites.sort_by_cached_key(|p| p.name.to_lowercase());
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

    pub(super) fn visible_servers(&self, cx: &App) -> Vec<u64> {
        let query = text(&self.search, cx).to_lowercase();
        self.catalog_rows(
            &query,
            &self.store.read(cx).data,
            &self.store.read(cx).expanded,
        )
        .into_iter()
        .filter_map(|row| match row {
            Row::Server(p, _) if !p.unavailable() => Some(p.id),
            _ => None,
        })
        .collect()
    }

    // Select all matching profiles, including descendants of closed groups.
    fn matching(&self, cx: &App) -> Vec<u64> {
        if self.filter != Filter::All {
            return self.visible_servers(cx);
        }
        let query = text(&self.search, cx).to_lowercase();
        self.store
            .read(cx)
            .data
            .profiles
            .iter()
            .filter(|p| !p.unavailable() && matches_query(p, &query))
            .map(|p| p.id)
            .collect()
    }
    fn check_matching(&self, cx: &mut Context<Self>) {
        let matching = self.matching(cx);
        self.check(cx, |checked| checked.extend(matching));
    }

    fn rows(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let query = text(&self.search, cx).to_lowercase();
        let data = &self.store.read(cx).data;
        match self.filter {
            Filter::All | Filter::Favorites | Filter::Recent => {
                rows.extend(
                    self.catalog_rows(&query, data, &self.store.read(cx).expanded)
                        .into_iter()
                        .map(|row| match row {
                            Row::Group(path, depth) => self.group_row(path, depth, &query, cx),
                            Row::Server(profile, depth) => self.profile_row(profile, depth, cx),
                        }),
                );
            }
            Filter::Live => {
                let Some(owner) = self.owner.upgrade() else {
                    return rows;
                };
                let w = owner.read(cx);
                let mut seen = BTreeSet::new();
                for (&id, slot) in &w.files {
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
                        let report = session.report();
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
                                        .label(session.status())
                                        .tooltip(format!("{} · {report}", label("copy")))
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
                                            .label(label("drive_retry"))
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
                                            .label(label("vault_remove"))
                                            .tooltip(label("ssh_forget"))
                                            .on_click(cx.listener(move |m, _, win, cx| {
                                                m.forget_login(key.clone(), win, cx);
                                            })),
                                    )
                                })
                                .into_any_element(),
                        );
                        for (&tab, other) in
                            w.files.iter().filter(|(_, slot)| slot.belongs_to(session))
                        {
                            let name = if other.terminal_tab {
                                label("server_terminal")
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

    pub(super) fn tree(&self, cx: &Context<Self>) -> AnyElement {
        let rows = self.rows(cx);
        let store = self.store.read(cx);
        let short = |id: &'static str, icon: assets::IconName| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(icon)
                .tooltip(label(id))
                .accessibility_label(label(id))
        };
        let pinned = self
            .owner
            .upgrade()
            .is_some_and(|w| w.read(cx).server_view.pinned);
        let pin_label = label(if pinned { "ssh_unpin" } else { "ssh_sidebar" });
        let owner = self.owner.clone();
        let right = owner
            .upgrade()
            .is_some_and(|w| w.read(cx).server_view.right);
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .when(!self.sidebar, |d| d.w(relative(0.38)))
            .when(self.sidebar, |d| d.flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .child(
                        Button::new("ssh-new")
                            .small()
                            .ghost()
                            .label(label("ssh_new"))
                            .on_click(cx.listener(|m, _, win, cx| m.open_profile(None, win, cx))),
                    )
                    .child(div().flex_1())
                    .child(self.legacy_menu(cx))
                    .when(!self.sidebar, |d| {
                        d.child(
                            short("server_group_new", assets::IconName::FolderPlus).on_click(
                                cx.listener(|m, _, win, cx| m.group_dialog(None, false, win, cx)),
                            ),
                        )
                    })
                    .child(
                        Button::new("pin-servers")
                            .small()
                            .ghost()
                            .icon(assets::IconName::Pin)
                            .toggled(pinned)
                            .tooltip(pin_label.clone())
                            .accessibility_label(pin_label)
                            .on_click(cx.listener(|m, _, win, cx| m.pin(win, cx))),
                    )
                    .when(self.sidebar, |d| {
                        d.child(
                            Button::new("server-placement")
                                .ghost()
                                .xsmall()
                                .label("⋯")
                                .tooltip(label("ssh_panel_options"))
                                .accessibility_label(label("ssh_panel_options"))
                                .dropdown_menu(move |mut menu, _, _| {
                                    for action in [
                                        if right { "ssh_left" } else { "ssh_right" },
                                        "ssh_wider",
                                        "ssh_narrower",
                                        "ssh_window",
                                    ] {
                                        let owner = owner.clone();
                                        menu =
                                            menu.item(PopupMenuItem::new(label(action)).on_click(
                                                move |_, win, cx| {
                                                    let _ = owner.update(cx, |w, cx| {
                                                        let state = &mut w.server_view;
                                                        match action {
                                                            "ssh_wider" => {
                                                                state.width =
                                                                    (state.width + 2).min(30)
                                                            }
                                                            "ssh_narrower" => {
                                                                state.width =
                                                                    (state.width - 2).max(16)
                                                            }
                                                            "ssh_window" => w.move_servers(win, cx),
                                                            _ => state.right = !state.right,
                                                        }
                                                        cx.notify();
                                                    });
                                                },
                                            ));
                                    }
                                    menu
                                }),
                        )
                        .child(
                            Button::new("server-hide")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Close)
                                .accessibility_label(label("ssh_hide"))
                                .tooltip(label("ssh_hide"))
                                .on_click(cx.listener(|m, _, win, cx| {
                                    let _ = m.owner.update(cx, |w, cx| w.toggle_servers(win, cx));
                                })),
                        )
                    }),
            )
            .child(
                Input::new(&self.search)
                    .id("server-search")
                    .small()
                    .aria_label(label("server_search")),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .flex_shrink_0()
                    .children(
                        [
                            (Filter::All, "server_all", assets::IconName::ListTree),
                            (Filter::Favorites, "server_favorite", assets::IconName::Star),
                            (Filter::Recent, "server_recent", assets::IconName::Clock),
                            (Filter::Live, "server_live", assets::IconName::MonitorDot),
                        ]
                        .map(|(filter, key, icon)| {
                            short(key, icon)
                                .toggled(self.filter == filter)
                                .on_click(cx.listener(move |m, _, _, cx| {
                                    m.filter = filter;
                                    cx.notify();
                                }))
                        }),
                    )
                    .child(div().flex_1())
                    .child(
                        short("server_sort", assets::IconName::ArrowDownAZ)
                            .toggled(store.data.alphabetic)
                            .disabled(store.busy)
                            .on_click(cx.listener(|m, _, win, cx| {
                                let mut next = m.store.read(cx).data.clone();
                                next.alphabetic = !next.alphabetic;
                                m.persist(next, m.selected, win, cx);
                            })),
                    ),
            )
            .when(self.filter != Filter::Live, |d| {
                let matching = self.matching(cx);
                let total = matching.len();
                let marked = matching
                    .iter()
                    .filter(|i| store.checked.contains(i))
                    .count();
                d.child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_1()
                        .px_1()
                        .child(
                            Checkbox::new("server-toggle-selection")
                                .accessibility_label(label("server_select_all"))
                                .checked(!matching.is_empty() && marked == matching.len())
                                .mixed(marked > 0 && marked < matching.len())
                                .disabled(store.busy || matching.is_empty())
                                .on_change(cx.listener(move |m, on, _, cx| {
                                    m.check(cx, |checked| {
                                        for id in &matching {
                                            if *on {
                                                checked.insert(*id);
                                            } else {
                                                checked.remove(id);
                                            }
                                        }
                                    })
                                })),
                        )
                        .child(
                            Button::new("server-select-all")
                                .ghost()
                                .xsmall()
                                .label(label("server_select_all"))
                                .disabled(store.busy || marked == total)
                                .on_click(cx.listener(|m, _, _, cx| m.check_matching(cx))),
                        )
                        .child(
                            Button::new("server-clear-all")
                                .ghost()
                                .xsmall()
                                .label(label("server_clear_all"))
                                .disabled(store.checked.is_empty())
                                .on_click(cx.listener(|m, _, _, cx| m.check(cx, BTreeSet::clear))),
                        ),
                )
            })
            .child(
                div()
                    .id("ssh-profiles")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(rows.is_empty(), |d| {
                        d.child(
                            div()
                                .py_2()
                                .text_color(cx.theme().muted_foreground)
                                .child(label(if store.busy {
                                    "loading"
                                } else {
                                    "server_empty"
                                })),
                        )
                    })
                    .children(rows),
            )
            .when(!store.checked.is_empty(), |d| {
                d.child(self.selection_actions(cx))
            })
            .into_any_element()
    }
}
