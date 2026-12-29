use super::*;

impl Manager {
    pub(super) fn connection_button(&self) -> menus::ConnectionButton {
        if self.sidebar {
            menus::ConnectionButton::Sidebar
        } else {
            menus::ConnectionButton::ServerDialog
        }
    }

    pub(super) fn open_connection_form(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.connection_button()
            .open(&self.owner, menus::Item::Connect, win, cx);
    }

    pub(super) fn enter_host(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.connection_button()
            .open(&self.owner, menus::Item::EnterHost, win, cx);
    }

    pub(super) fn current_group(&self, cx: &App) -> String {
        match self.visible_target(cx) {
            Some(Target::Group(path)) => path,
            Some(Target::Profile(id)) => self
                .store
                .read(cx)
                .data
                .profile(id)
                .map(|p| p.group.clone())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    pub(super) fn properties(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        match self.single_target(cx) {
            Some(Target::Group(path)) => self.folder_properties(&path, win, cx),
            Some(Target::Profile(id))
                if self
                    .store
                    .read(cx)
                    .data
                    .profile(id)
                    .is_some_and(|p| !p.unavailable()) =>
            {
                self.open_profile(Some(id), win, cx)
            }
            _ => {}
        }
    }

    pub(super) fn find_button(&self, cx: &Context<Self>) -> Button {
        tool(
            "server-find-dialog",
            "server.actions.find",
            assets::IconName::Search,
            "Ctrl+F",
        )
        .on_click(cx.listener(|m, _, win, cx| m.find_dialog(win, cx)))
    }

    pub(super) fn list_actions(&self, cx: &Context<Self>) -> Div {
        use crate::sidebar_tree::action as icon;
        let store = self.store.read(cx);
        let disabled = store.busy || store.path.is_none();
        sidebar_tree::list_actions(cx)
            .when(storage_form::available_kinds().next().is_some(), |d| {
                d.child(
                    icon("ssh-new", assets::IconName::Plus, "ssh.profile.new")
                        .disabled(disabled)
                        .on_click(cx.listener(|m, _, win, cx| m.open_profile(None, win, cx))),
                )
            })
            .child(
                icon(
                    "server.groups.new",
                    assets::IconName::FolderPlus,
                    "server.groups.new",
                )
                .disabled(disabled)
                .on_click(
                    cx.listener(|m, _, win, cx| m.new_group_in(&m.current_group(cx), win, cx)),
                ),
            )
            .when(enabled(Plugin::Import), |d| d.child(self.legacy_menu(cx)))
            .child(
                tool(
                    "server-refresh",
                    "common.refresh",
                    assets::IconName::RefreshCw,
                    "Ctrl+F5",
                )
                .disabled(disabled)
                .on_click(cx.listener(|m, _, win, cx| m.refresh_profiles(win, cx))),
            )
    }

    pub(super) fn selection_tools(&self, row: Div, narrow: bool, cx: &Context<Self>) -> Div {
        use assets::IconName as Icon;
        let store = self.store.read(cx);
        let readonly = store.busy || store.path.is_none();
        let current = self.single_target(cx);
        let current_profile = match current {
            Some(Target::Profile(id)) => store.data.profile(id),
            _ => None,
        };
        let empty = current.is_none() && store.mark_count() == 0;
        let can_edit_batch = !store.checked.is_empty()
            && !(store.mark_count() == 1
                && store.cursor.is_some_and(|id| store.checked.contains(&id)))
            && store
                .data
                .profiles
                .iter()
                .all(|p| !store.checked.contains(&p.id) || p.storage.is_none());
        row.when(menus::Item::EnterHost.available(), |d| {
            d.child(self.connection_button().render(self.owner.clone(), cx))
        })
        .when(!narrow, |d| {
            d.child(
                tool("server-cut", "server.actions.cut", Icon::Scissors, "Ctrl+X")
                    .disabled(empty || readonly)
                    .on_click(cx.listener(|m, _, _, cx| m.copy_selection(None, true, cx))),
            )
            .child(
                tool("server-copy", "server.actions.copy", Icon::Copy, "Ctrl+C")
                    .disabled(empty)
                    .on_click(cx.listener(|m, _, _, cx| m.copy_selection(None, false, cx))),
            )
            .child(
                tool(
                    "server-paste",
                    "server.actions.paste",
                    Icon::ClipboardPaste,
                    "Ctrl+V",
                )
                .disabled(!self.can_paste() || readonly)
                .on_click(cx.listener(|m, _, win, cx| m.paste(&m.current_group(cx), win, cx))),
            )
        })
        .child(
            tool(
                "server-duplicate",
                "server.actions.duplicate",
                Icon::CopyPlus,
                "Ctrl+D",
            )
            .disabled(
                current_profile.is_none_or(|p| matches!(p.storage, Some(Storage::Unavailable(_))))
                    || readonly,
            )
            .on_click(cx.listener(|m, _, win, cx| {
                if let Some(Target::Profile(id)) = m.single_target(cx) {
                    m.duplicate_profile(id, win, cx)
                }
            })),
        )
        .when(can_edit_batch, |d| {
            d.child(
                sidebar_tree::action("server-batch", Icon::Pencil, "server.edit.edit_many")
                    .disabled(readonly)
                    .on_click(cx.listener(|m, _, win, cx| m.open_batch(win, cx))),
            )
        })
        .when(!can_edit_batch, |d| {
            d.child(
                tool(
                    "server-properties",
                    "server.actions.properties",
                    Icon::Pencil,
                    "Alt+Enter",
                )
                .disabled(
                    current.is_none()
                        || current_profile.is_some_and(Profile::unavailable)
                        || readonly,
                )
                .on_click(cx.listener(|m, _, win, cx| m.properties(win, cx))),
            )
        })
    }
}

fn tool(id: &'static str, key: &'static str, icon: assets::IconName, keys: &str) -> Button {
    sidebar_tree::action(id, icon, key).tooltip(format!(
        "{} · {}",
        label(key),
        itinavis::shortcut(keys)
    ))
}
