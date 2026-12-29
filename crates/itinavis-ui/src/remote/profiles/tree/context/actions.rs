use super::*;

#[derive(PartialEq, Eq)]
pub(super) struct Clipboard {
    folder: Option<(String, Vec<String>)>,
    profiles: Vec<Profile>,
    cut: bool,
}

impl Clipboard {
    fn folder(data: &Catalog, path: &str, cut: bool) -> Self {
        let groups = data
            .groups
            .iter()
            .filter(|g| group_contains(path, g))
            .cloned()
            .collect();
        let profiles = data
            .profiles
            .iter()
            .filter(|p| group_contains(path, &p.group))
            .cloned()
            .collect();
        Self {
            folder: Some((path.to_owned(), groups)),
            profiles,
            cut,
        }
    }

    fn paste(&self, before: &Catalog, group: &str) -> Result<Catalog, &'static str> {
        let mut next = before.clone();
        if let Some((old, groups)) = &self.folder {
            if group_contains(old, group) {
                return Err("server.groups.error");
            }
            if self.cut && *self != Self::folder(before, old, true) {
                return Err("ssh.profile.conflict");
            }
            let name = old.rsplit('/').next().unwrap_or(old);
            let base = movement::join(group, name);
            if self.cut && &base == old {
                return Ok(next);
            }
            let mut path = base.clone();
            let mut suffix = 1;
            while before.groups.contains(&path) {
                path = format!("{base} ({suffix})");
                suffix += 1;
            }
            if self.cut {
                next.rename_group(old, &path)?;
            } else {
                for child in groups {
                    next.ensure_group(&format!("{path}{}", &child[old.len()..]))?;
                }
                for original in &self.profiles {
                    let mut p = original.clone();
                    p.id = next.new_id();
                    p.prefs.last_identity = None;
                    p.group.replace_range(..old.len(), &path);
                    next.profiles.push(p);
                }
            }
            next.validate()?;
            return Ok(next);
        }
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
    pub(in crate::remote::profiles::tree) fn toggle_transfers(&self, cx: &mut Context<Self>) {
        self.store.update(cx, |s, cx| {
            s.show_transfers = !s.show_transfers;
            s.save_tree(cx);
            cx.notify();
        });
    }

    pub(super) fn reset_selected_appearance(
        &mut self,
        single: Option<u64>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let s = self.store.read(cx);
        let mut next = s.data.clone();
        for p in &mut next.profiles {
            if single.map_or_else(|| s.checked.contains(&p.id), |id| id == p.id)
                && p.storage.is_none()
            {
                p.prefs.clear_appearance();
            }
        }
        if next != s.data {
            self.persist(next, None, win, cx);
        }
    }

    fn clipboard_items(&self, single: Option<u64>, cut: bool, cx: &App) -> Vec<Clipboard> {
        let store = self.store.read(cx);
        if single.is_some() || store.mark_count() == 0 {
            return match single
                .map(Target::Profile)
                .or_else(|| self.visible_target(cx))
            {
                Some(Target::Group(path)) => vec![Clipboard::folder(&store.data, &path, cut)],
                Some(Target::Profile(id)) => store
                    .data
                    .profile(id)
                    .map(|p| Clipboard {
                        folder: None,
                        profiles: vec![p.clone()],
                        cut,
                    })
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            };
        }
        // Snapshot each complete branch once, including empty descendants.
        let roots: Vec<_> = store
            .checked_groups
            .iter()
            .filter(|g| {
                !store
                    .checked_groups
                    .iter()
                    .any(|parent| parent != *g && group_contains(parent, g))
            })
            .collect();
        let mut items: Vec<_> = roots
            .iter()
            .map(|g| Clipboard::folder(&store.data, g, cut))
            .collect();
        let profiles: Vec<_> = self
            .launch_profiles(None, store)
            .into_iter()
            .filter(|p| !roots.iter().any(|g| group_contains(g, &p.group)))
            .cloned()
            .collect();
        if !profiles.is_empty() {
            items.push(Clipboard {
                folder: None,
                profiles,
                cut,
            });
        }
        items
    }

    pub(in crate::remote::profiles::tree) fn copy_selection(
        &mut self,
        single: Option<u64>,
        cut: bool,
        cx: &mut Context<Self>,
    ) {
        let items = self.clipboard_items(single, cut, cx);
        if !items.is_empty() {
            self.server_context.clipboard = Some(items);
            cx.notify();
        }
    }

    pub(super) fn copy_folder(&mut self, path: &str, cut: bool, cx: &mut Context<Self>) {
        self.server_context.clipboard = Some(vec![Clipboard::folder(
            &self.store.read(cx).data,
            path,
            cut,
        )]);
        cx.notify();
    }

    pub(in crate::remote::profiles::tree) fn copy_path(
        &self,
        single: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let mut paths = Vec::new();
        for item in self.clipboard_items(single, false, cx) {
            if let Some((folder, _)) = item.folder {
                paths.push(folder);
            } else {
                paths.extend(
                    item.profiles
                        .iter()
                        .map(|p| movement::join(&p.group, &p.name)),
                );
            }
        }
        let path = paths.join("\n");
        if !path.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(path));
        }
    }

    pub(in crate::remote::profiles::tree) fn paste(
        &mut self,
        group: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(clipboard) = &self.server_context.clipboard else {
            return;
        };
        let s = self.store.read(cx);
        if s.busy || s.path.is_none() {
            return;
        }
        match clipboard
            .iter()
            .try_fold(s.data.clone(), |data, item| item.paste(&data, group))
        {
            Ok(next) => {
                if clipboard.iter().any(|item| item.cut) {
                    self.server_context.clipboard = None;
                }
                self.persist(next, None, win, cx);
            }
            Err(key) => {
                self.error = Some(key);
                cx.notify();
            }
        }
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
                m.paste(&group, win, cx);
            }));
        }
        menu
    }

    pub(super) fn export_selection(
        &mut self,
        target: &Target,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = self.store.read(cx);
        let ids = self
            .action_profiles(target, store)
            .iter()
            .map(|p| p.id)
            .collect();
        let backup = ServerBackup::selected(&store.data, &ids);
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

    pub(in crate::remote::profiles::tree) fn refresh_profiles(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        menu.submenu_with_icon(
            Some(assets::IconName::FolderSearch.into()),
            label("server.actions.tree"),
            win,
            cx,
            move |mut menu, _, cx| {
                let Some(manager) = owner.upgrade() else {
                    return menu;
                };
                let m = manager.read(cx);
                let store = m.store.read(cx);
                menu = menu
                    .item(action(&owner, "server.actions.find", Self::find_dialog))
                    .item(action(&owner, "server.actions.next", Self::find_next));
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
                    for (order, key) in [
                        (TreeOrder::Alphabetic, "server.catalog.by_name"),
                        (TreeOrder::Logical, "server.catalog.logical"),
                        (TreeOrder::Manual, "server.catalog.manual"),
                    ] {
                        menu = menu.item(
                            action(&owner, key, move |m, _, cx| m.order(order, cx))
                                .checked(store.order == order),
                        );
                    }
                    menu = menu.item(action(&owner, "server.catalog.reset_order", |m, _, cx| {
                        m.reset_order(cx)
                    }));
                }
                menu.item(
                    action(&owner, "server.show_transfers", |m, _, cx| {
                        m.toggle_transfers(cx)
                    })
                    .checked(store.show_transfers),
                )
                .item(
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
