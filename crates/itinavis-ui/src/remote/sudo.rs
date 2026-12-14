//! Privilege belongs to one SFTP source, never to the shared SSH transport.
use super::*;
use gpui_kit::component::button::ButtonVariant;

#[cfg(test)]
mod tests;

impl FileSlot {
    pub(crate) fn is_elevated(&self, cx: &App) -> bool {
        !self.terminal_tab && self.pane.read(cx).folder().source.is_elevated()
    }
}

impl Workspace {
    pub(crate) fn sudo_badge(id: PaneId, cx: &App) -> impl IntoElement + use<> {
        div()
            .id(("sudo-badge", id))
            .test_support()
            .flex_shrink_0()
            .text_xs()
            .px_1()
            .rounded(cx.theme().radius)
            .bg(cx.theme().button_danger)
            .text_color(cx.theme().button_danger_foreground)
            .child("SUDO")
    }

    pub(crate) fn sudo_button(&self, id: PaneId, cx: &Context<Self>) -> AnyElement {
        let slot = &self.files[&id];
        let elevated = slot.is_elevated(cx);
        let busy = self.sudo_opening.contains(&slot.pane.entity_id());
        let hint = label(if elevated {
            "sudo_files_off"
        } else {
            "sudo_files_open"
        });
        Button::new(("sftp-sudo", id))
            .small()
            .when(elevated, |b| b.danger().label("SUDO"))
            .when(!elevated, |b| b.ghost().label("sudo"))
            .loading(busy)
            .disabled(busy || (!elevated && slot.session.as_ref().is_none_or(|s| s.disconnected())))
            .tooltip(hint.clone())
            .accessibility_label(hint)
            .on_click(cx.listener(move |w, _, win, cx| w.toggle_sudo(id, win, cx)))
            .into_any_element()
    }

    pub(crate) fn toggle_sudo(&mut self, id: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let Some(session) = slot.session.as_ref() else {
            return;
        };
        let source = slot.pane.entity_id();
        if slot.terminal_tab
            || slot.attempt.is_some()
            || slot.resume.is_some()
            || !session.has_terminal()
            || self.sudo_opening.contains(&source)
        {
            return;
        }
        let Some(ordinary) = session.files.get() else {
            return;
        };
        if slot.is_elevated(cx) {
            self.leave_sudo(id, session.clone(), win, cx);
            return;
        }
        let folder = slot.pane.read(cx).folder();
        if !Arc::ptr_eq(&ordinary.source, &folder.source) || session.disconnected() {
            self.notice = Some(label("sudo_files_failed"));
            cx.notify();
            return;
        }
        let owner = cx.weak_entity();
        let title = session.title.clone();
        let path = folder.path.clone();
        self.activate(id, cx);
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let path = path.clone();
            dialog
                .confirm()
                .title(label("sudo_files_question"))
                .description(format!(
                    "{} · {}\n{}",
                    title,
                    path.display(),
                    label("sudo_files_warning")
                ))
                .button_props(buttons("sudo_files_confirm").ok_variant(ButtonVariant::Danger))
                .on_ok(move |_, win, cx| {
                    let _ =
                        owner.update(cx, |w, cx| w.start_sudo(id, source, path.clone(), win, cx));
                    true
                })
        });
    }

    fn start_sudo(
        &mut self,
        id: PaneId,
        source: EntityId,
        path: PathBuf,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let Some(session) = slot.session.clone() else {
            return;
        };
        if slot.pane.entity_id() != source
            || slot.is_elevated(cx)
            || slot.terminal_tab
            || slot.attempt.is_some()
            || !self.sudo_opening.insert(source)
        {
            return;
        }
        let live = session.clone();
        self.notice = None;
        let job = cx.background_spawn(async move {
            live.connection
                .as_ref()
                .ok_or(ConnectError::SudoUnavailable)?
                .sudo_files()
        });
        cx.spawn_in(win, async move |w, cx| {
            let result = job.await;
            let _ = w.update_in(cx, |w, win, cx| {
                w.sudo_opening.remove(&source);
                cx.notify();
                let Some(slot) = w.files.get(&id) else { return };
                if slot.pane.entity_id() != source
                    || !slot.belongs_to(&session)
                    || slot.attempt.is_some()
                {
                    return;
                }
                let Ok(mut folder) = result else {
                    w.notice = Some(format!(
                        "{} · {}",
                        session.title,
                        label("sudo_files_failed")
                    ));
                    return;
                };
                if !folder.source.is_elevated() || session.disconnected() {
                    w.notice = Some(label("sudo_files_failed"));
                    return;
                }
                let bookmarks = slot.bookmarks.clone();
                // Preserve the exact path confirmed by the user. Do not cache
                // this source in Live.files, including when duplicating the tab.
                folder.path = path;
                let active = w.active;
                w.create_tab(id, Some(folder), win, cx);
                w.bind_session(w.active, session, bookmarks, None, cx);
                if active != id {
                    w.select_tab(active, win, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn leave_sudo(
        &mut self,
        id: PaneId,
        session: Arc<Live>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ordinary) = session.files.get().cloned() else {
            return;
        };
        let slot = &self.files[&id];
        let transfers = self
            .transfers
            .active_for(&slot.pane.read(cx).folder().source);
        if !slot.pinned
            && let Some(sibling) = self.groups[&self.group(id)].tabs.iter().copied().find(|t| {
                let other = &self.files[t];
                other.belongs_to(&session)
                    && !other.terminal_tab
                    && other.attempt.is_none()
                    && Arc::ptr_eq(&other.pane.read(cx).folder().source, &ordinary.source)
            })
        {
            self.close_tab(id, win, cx);
            self.select_tab(sibling, win, cx);
        } else {
            // The ordinary tab may have been closed or moved into another window.
            let (bookmarks, title, pinned) =
                (slot.bookmarks.clone(), slot.title.clone(), slot.pinned);
            self.add_files(id, ordinary, win, cx);
            self.bind_session(id, session, bookmarks, None, cx);
            let restored = self.files.get_mut(&id).unwrap();
            restored.title = title;
            restored.pinned = pinned;
            self.select_tab(id, win, cx);
        }
        if !transfers.is_empty() {
            self.notice = Some(label("transfer_continues"));
        }
        cx.notify();
    }
}
