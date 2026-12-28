use super::*;

impl Manager {
    pub(super) fn quick_connect(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        if !self.sidebar {
            win.close_dialog(cx);
        }
        win.defer(cx, move |win, cx| {
            let _ = owner.update(cx, |w, cx| w.quick_connect(win, cx));
        });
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
        match self.visible_target(cx) {
            Some(Target::Group(path)) => self.group_dialog(Some(path), win, cx),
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

    pub(super) fn toolbar(&self, narrow: bool, cx: &Context<Self>) -> AnyElement {
        use assets::IconName as Icon;
        let action = |id, key, icon, keys: &str| {
            sidebar_tree::action(id, icon, key).tooltip(format!(
                "{} · {}",
                label(key),
                itinavis::shortcut(keys)
            ))
        };
        let store = self.store.read(cx);
        let readonly = store.busy || store.path.is_none();
        let current = self.visible_target(cx);
        let current_profile = match current {
            Some(Target::Profile(id)) => store.data.profile(id),
            _ => None,
        };
        let empty = current.is_none() && store.mark_count() == 0;
        div()
            .flex()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .gap_0p5()
            .when(SshChannels::current().any(), |d| {
                d.child(
                    action(
                        "server-quick",
                        "ssh.sidebar.quick_connect",
                        Icon::Link,
                        "Alt+Q",
                    )
                    .on_click(cx.listener(|m, _, win, cx| m.quick_connect(win, cx))),
                )
            })
            .child(
                action(
                    "server-find-dialog",
                    "server.actions.find",
                    Icon::Search,
                    "Ctrl+F",
                )
                .on_click(cx.listener(|m, _, win, cx| m.find_dialog(win, cx))),
            )
            .child(
                action(
                    "server-refresh",
                    "common.refresh",
                    Icon::RefreshCw,
                    "Ctrl+F5",
                )
                .disabled(readonly)
                .on_click(cx.listener(|m, _, win, cx| m.refresh_profiles(win, cx))),
            )
            .when(!narrow, |d| {
                d.child(
                    action("server-cut", "server.actions.cut", Icon::Scissors, "Ctrl+X")
                        .disabled(empty || readonly)
                        .on_click(cx.listener(|m, _, _, cx| m.copy_selection(true, cx))),
                )
                .child(
                    action("server-copy", "server.actions.copy", Icon::Copy, "Ctrl+C")
                        .disabled(empty)
                        .on_click(cx.listener(|m, _, _, cx| m.copy_selection(false, cx))),
                )
                .child(
                    action(
                        "server-paste",
                        "server.actions.paste",
                        Icon::ClipboardPaste,
                        "Ctrl+V",
                    )
                    .disabled(!self.can_paste() || readonly)
                    .on_click(cx.listener(|m, _, win, cx| m.paste(&m.current_group(cx), win, cx))),
                )
                .child(
                    action(
                        "server-duplicate",
                        "server.actions.duplicate",
                        Icon::CopyPlus,
                        "Ctrl+D",
                    )
                    .disabled(
                        current_profile
                            .is_none_or(|p| matches!(p.storage, Some(Storage::Unavailable(_))))
                            || readonly,
                    )
                    .on_click(cx.listener(|m, _, win, cx| {
                        if let Some(Target::Profile(id)) = m.visible_target(cx) {
                            m.duplicate_profile(id, win, cx)
                        }
                    })),
                )
                .child(
                    action(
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
            .into_any_element()
    }
}
