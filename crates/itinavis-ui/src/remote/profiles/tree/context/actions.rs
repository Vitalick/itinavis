use super::*;

pub(super) struct Clipboard {
    profiles: Vec<Profile>,
    cut: bool,
}

impl Clipboard {
    fn paste(&self, before: &Catalog, group: &str) -> Result<Catalog, &'static str> {
        let mut next = before.clone();
        let mut names: BTreeSet<_> = before
            .profiles
            .iter()
            .filter(|p| p.group == group)
            .map(|p| p.name.to_lowercase())
            .collect();
        for original in &self.profiles {
            if self.cut && before.profile(original.id) != Some(original) {
                return Err("ssh.profile.conflict");
            }
            if self.cut && original.group == group {
                continue;
            }
            let mut profile = original.clone();
            profile.group = group.to_string();
            let mut suffix = 2;
            while !names.insert(profile.name.to_lowercase()) {
                profile.name = format!("{} ({suffix})", original.name);
                suffix += 1;
            }
            if self.cut {
                let slot = next
                    .profiles
                    .iter_mut()
                    .find(|p| p.id == profile.id)
                    .ok_or("ssh.profile.conflict")?;
                *slot = profile;
            } else {
                profile.id = next.new_id();
                profile.prefs.last_identity = None;
                next.profiles.push(profile);
            }
        }
        next.validate()?;
        Ok(next)
    }
}

impl Manager {
    pub(super) fn reset_selected_appearance(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let s = self.store.read(cx);
        let mut next = s.data.clone();
        for p in &mut next.profiles {
            if s.checked.contains(&p.id) && p.storage.is_none() {
                p.prefs.clear_appearance();
            }
        }
        if next != s.data {
            self.persist(next, None, win, cx);
        }
    }

    pub(super) fn copy_selection(&mut self, cut: bool, cx: &mut Context<Self>) {
        let profiles = self
            .launch_profiles(None, self.store.read(cx))
            .into_iter()
            .cloned()
            .collect();
        self.server_context.clipboard = Some(Clipboard { profiles, cut });
        cx.notify();
    }

    pub(in crate::remote::profiles::tree) fn paste_item(
        mut menu: PopupMenu,
        owner: &WeakEntity<Self>,
        group: &str,
        disabled: bool,
        cx: &App,
    ) -> PopupMenu {
        if !disabled
            && owner
                .upgrade()
                .is_some_and(|m| m.read(cx).server_context.clipboard.is_some())
        {
            let group = group.to_owned();
            menu = menu.item(action(owner, "server.actions.paste", move |m, win, cx| {
                let Some(clipboard) = &m.server_context.clipboard else {
                    return;
                };
                match clipboard.paste(&m.store.read(cx).data, &group) {
                    Ok(next) => {
                        if clipboard.cut {
                            m.server_context.clipboard = None;
                        }
                        m.persist(next, None, win, cx);
                    }
                    Err(key) => {
                        m.error = Some(key);
                        cx.notify();
                    }
                }
            }));
        }
        menu
    }

    pub(super) fn export_selection(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let backup = ServerBackup::selected(&store.data, &store.checked);
        if backup.len() == 0 {
            return;
        }
        let dir = std::env::home_dir().unwrap_or_default();
        let picker = cx.prompt_for_new_path(&dir, Some("itinavis-servers.json"));
        cx.spawn_in(win, async move |owner, cx| {
            let result = match picker.await {
                Ok(Ok(Some(path))) => {
                    cx.background_spawn(async move {
                        crate::preferences::write_server_backup(backup, &path)
                    })
                    .await
                }
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(e)) => Err(std::io::Error::other(e)),
            };
            let _ = owner.update(cx, |m, cx| {
                m.error = result.err().map(|_| "ssh.profile.write_error");
                cx.notify();
            });
        })
        .detach();
    }

    fn set_all_groups_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if text(&self.search, cx).is_empty() {
            self.store.update(cx, |s, cx| {
                s.expanded.clear();
                if expanded {
                    s.expanded.extend(s.data.groups.iter().cloned());
                }
                s.save_tree(cx);
                cx.notify();
            });
        } else {
            self.collapsed_search_groups.clear();
            if !expanded {
                self.collapsed_search_groups
                    .extend(self.store.read(cx).data.groups.iter().cloned());
            }
        }
        cx.notify();
    }

    fn find_next(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let query = text(&self.search, cx).to_lowercase();
        let rows = self.catalog_rows(&query, self.store.read(cx));
        let current = self.tree_cursor(cx);
        let matches = rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| match row {
                Row::Server(p, _) => Some((i, p.id)),
                _ => None,
            })
            .collect::<Vec<_>>();
        if matches.is_empty() {
            self.focus_search(win, cx);
            return;
        }
        let index = matches
            .iter()
            .position(|(_, id)| Some(*id) == current)
            .map_or(0, |i| (i + 1) % matches.len());
        let (row, id) = matches[index];
        self.clear_marks(cx);
        self.point_to(id, cx);
        self.server_context.scroll.scroll_to_item(row);
        cx.notify();
    }

    fn refresh_profiles(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let s = self.store.read(cx);
        let Some(path) = s.path.clone().filter(|_| !s.busy) else {
            return;
        };
        self.store.update(cx, |s, cx| {
            s.busy = true;
            cx.notify();
            let read = cx.background_spawn(async move {
                catalog::load(&path).map(|data| {
                    let undo = catalog::before_import(&path, &data).is_ok();
                    (data, undo)
                })
            });
            cx.spawn(async move |store, cx| {
                let result = read.await;
                let _ = store.update(cx, |s, cx| {
                    s.busy = false;
                    match result {
                        Ok((data, undo)) => {
                            s.error = None;
                            s.can_undo_import = undo;
                            s.replace_data(data, cx);
                        }
                        Err(_) => s.error = Some("ssh.profile.read_error"),
                    }
                    cx.notify();
                });
            })
            .detach();
        });
        self.selected = None;
        self.error = None;
        cx.notify();
    }

    pub(in crate::remote::profiles::tree) fn tree_menu(
        menu: PopupMenu,
        owner: &WeakEntity<Self>,
        win: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let owner = owner.clone();
        menu.submenu(
            label("server.actions.tree"),
            win,
            cx,
            move |mut menu, _, cx| {
                let Some(manager) = owner.upgrade() else {
                    return menu;
                };
                let m = manager.read(cx);
                let store = m.store.read(cx);
                menu = menu.item(action(&owner, "server.actions.find", |m, w, cx| {
                    m.focus_search(w, cx)
                }));
                if !text(&m.search, cx).is_empty() {
                    menu = menu.item(action(&owner, "server.actions.next", Self::find_next));
                }
                if m.filter == Filter::All && !store.data.groups.is_empty() {
                    menu = menu
                        .item(action(&owner, "server.actions.expand", |m, _, cx| {
                            m.set_all_groups_expanded(true, cx)
                        }))
                        .item(action(&owner, "server.actions.collapse", |m, _, cx| {
                            m.set_all_groups_expanded(false, cx)
                        }));
                }
                menu = menu
                    .item(
                        action(&owner, "common.refresh", Self::refresh_profiles)
                            .disabled(store.busy),
                    )
                    .separator();
                if matches!(m.filter, Filter::All | Filter::Favorites) {
                    for (alpha, key) in [
                        (true, "server.catalog.by_name"),
                        (false, "server.catalog.manual"),
                    ] {
                        menu = menu.item(
                            action(&owner, key, move |m, _, cx| m.order(alpha, cx))
                                .checked(store.alphabetic == alpha),
                        );
                    }
                }
                menu.item(
                    action(&owner, "server.show_details", |m, _, cx| {
                        m.store.update(cx, |s, cx| {
                            s.show_details = !s.show_details;
                            s.save_tree(cx);
                            cx.notify();
                        })
                    })
                    .checked(store.show_details),
                )
            },
        )
    }
}
