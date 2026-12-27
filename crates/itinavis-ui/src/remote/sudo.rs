//! Privilege belongs to one SFTP source, never to the shared SSH transport.
use super::*;
use gpui_kit::component::button::ButtonVariant;
use itinavis_ssh::{SudoAccess, SudoPassword};
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

#[derive(Clone)]
struct SudoTarget {
    id: PaneId,
    source: EntityId,
    session: Arc<Live>,
    path: PathBuf,
}

impl SudoTarget {
    fn matches(&self, slot: &FileSlot) -> bool {
        slot.pane.entity_id() == self.source
            && slot.belongs_to(&self.session)
            && !slot.terminal_tab
            && !slot.direct_root()
            && slot.attempt.is_none()
            && slot.resume.is_none()
    }
}

impl FileSlot {
    pub(crate) fn is_elevated(&self, cx: &App) -> bool {
        !self.terminal_tab
            && self
                .pane
                .read(cx)
                .folder()
                .host_entry()
                .source
                .is_elevated()
    }

    pub(crate) fn direct_root(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.diagnostics.root_login)
    }

    pub(crate) fn privilege_marker(&self, cx: &App) -> Option<&'static str> {
        if self.is_elevated(cx) {
            Some("SUDO")
        } else {
            self.direct_root().then_some("ROOT")
        }
    }
}

impl Workspace {
    pub(crate) fn privilege_badge(
        id: PaneId,
        name: &'static str,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let badge = if name == "ROOT" {
            "root-badge"
        } else {
            "sudo-badge"
        };
        div()
            .id((badge, id))
            .test_support()
            .flex_shrink_0()
            .text_size(rems(0.625))
            .line_height(rems(1.))
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .px_1()
            .rounded(cx.theme().radius)
            .bg(cx.theme().button_danger)
            .text_color(cx.theme().button_danger_foreground)
            .child(name)
    }

    pub(crate) fn session_tools(
        &self,
        id: PaneId,
        pane: &FilePane,
        show_labels: bool,
        owner: &WeakEntity<Self>,
        cx: &App,
    ) -> Option<AnyElement> {
        let slot = self.files.get(&id)?;
        let session = slot.session.as_ref()?;
        if slot.terminal_tab
            || slot.attempt.is_some()
            || slot.resume.is_some()
            || !session.has_ssh_transport()
            || pane.is_activity()
            || pane.folder().source.archive_file().is_some()
        {
            return None;
        }
        let elevated = pane.folder().source.is_elevated();
        let busy = self.sudo_opening.contains(&slot.pane.entity_id());
        let offline = session.disconnected();
        let ssh = session.has_terminal();
        let sudo = !slot.direct_root() && enabled(Plugin::Sftp);
        if !ssh && !sudo {
            return None;
        }
        let hint = label(if elevated {
            "sudo.files_off"
        } else {
            "sudo.files_open"
        });
        let open = label(if self.linked_shell(id, cx).is_some() {
            "terminal.layout.linked_ssh"
        } else {
            "terminal.layout.open_ssh"
        });
        let action = |handler: fn(&mut Self, PaneId, &mut Window, &mut Context<Self>)| {
            let owner = owner.clone();
            let source = slot.pane.entity_id();
            move |_: &ClickEvent, win: &mut Window, cx: &mut App| {
                let _ = owner.update(cx, |w, cx| {
                    if w.files
                        .get(&id)
                        .is_some_and(|s| s.pane.entity_id() == source)
                    {
                        w.activate(id, cx);
                        handler(w, id, win, cx);
                    }
                });
            }
        };
        Some(
            div()
                .id(("file-session", id))
                .test_support()
                // These buttons choose their own destination. A queued file-pane
                // activation must not steal focus back from the linked shell.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap_0p5()
                .when(ssh, |row| {
                    row.child(
                        Button::new(("tab-terminal", id))
                            .small()
                            .ghost()
                            .compact()
                            .icon(assets::IconName::SquareTerminal)
                            .when(show_labels, |b| b.label("SSH"))
                            .accessibility_label(open.clone())
                            .tooltip(format!("{open}  {}", itinavis::shortcut("Ctrl+↓")))
                            .disabled(offline)
                            .on_click(action(Self::linked_terminal)),
                    )
                    .child(
                        Self::cd_here_button(id)
                            .disabled(offline || !pane.ready())
                            .on_click(action(Self::cd_here)),
                    )
                })
                .when(sudo, |row| {
                    row.child(
                        Button::new(("sftp-sudo", id))
                            .small()
                            .compact()
                            .when(elevated, |b| b.danger().icon(assets::IconName::ShieldOff))
                            .when(!elevated, |b| b.ghost().icon(assets::IconName::Shield))
                            .when(show_labels, |b| {
                                b.label(if elevated { "SUDO" } else { "sudo" })
                            })
                            .loading(busy)
                            .disabled(busy || (!elevated && (offline || !pane.ready())))
                            .tooltip(hint.clone())
                            .accessibility_label(hint)
                            .on_click(action(Self::toggle_sudo)),
                    )
                })
                .into_any_element(),
        )
    }

    pub(crate) fn toggle_sudo(&mut self, id: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        if !enabled(Plugin::Sftp) {
            self.notice = Some(label("plugins.unavailable"));
            cx.notify();
            return;
        }
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        let Some(session) = slot.session.as_ref() else {
            return;
        };
        let source = slot.pane.entity_id();
        if slot.terminal_tab
            || slot.direct_root()
            || slot.attempt.is_some()
            || slot.resume.is_some()
            || !session.has_ssh_transport()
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
            self.notice = Some(label("sudo.files_failed"));
            cx.notify();
            return;
        }
        let owner = cx.weak_entity();
        let target = SudoTarget {
            id,
            source,
            session: session.clone(),
            path: folder.path.clone(),
        };
        self.activate(id, cx);
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let target = target.clone();
            dialog
                .confirm()
                .title(label("sudo.files_question"))
                .description(format!(
                    "{} · {}\n{}",
                    target.session.title,
                    target.path.display(),
                    label("sudo.files_warning")
                ))
                .footer(buttons("sudo.files_confirm").ok_variant(ButtonVariant::Danger))
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| w.start_sudo(target.clone(), None, win, cx));
                    true
                })
        });
    }

    fn start_sudo(
        &mut self,
        target: SudoTarget,
        answer: Option<(SudoPassword, Zeroizing<String>)>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = target.id;
        let Some(slot) = self.files.get(&id) else {
            return;
        };
        if !target.matches(slot)
            || slot.is_elevated(cx)
            || target.session.disconnected()
            || !self.sudo_opening.insert(target.source)
        {
            return;
        }
        let live = target.session.clone();
        self.notice = None;
        let job = cx.background_spawn(async move {
            if let Some((send, password)) = answer {
                return send(&password).map(SudoAccess::Ready);
            }
            live.connection
                .as_ref()
                .ok_or(ConnectError::SudoUnavailable)?
                .sudo_files()
        });
        cx.spawn_in(win, async move |w, cx| {
            let result = job.await;
            let _ = w.update_in(cx, |w, win, cx| {
                w.sudo_opening.remove(&target.source);
                cx.notify();
                let Some(slot) = w.files.get(&id) else { return };
                if !target.matches(slot) {
                    return;
                }
                let mut folder = match result {
                    Ok(SudoAccess::Ready(folder)) => folder,
                    Ok(SudoAccess::Password(send)) => {
                        w.sudo_password(target, send, win, cx);
                        return;
                    }
                    Err(error) => {
                        let key = if matches!(error, ConnectError::SudoDenied) {
                            "sudo.files_denied"
                        } else {
                            "sudo.files_failed"
                        };
                        w.notice = Some(format!("{} · {}", target.session.title, label(key)));
                        return;
                    }
                };
                if !folder.source.is_elevated() || target.session.disconnected() {
                    w.notice = Some(label("sudo.files_failed"));
                    return;
                }
                let bookmarks = slot.bookmarks.clone();
                // Preserve the exact path confirmed by the user. Do not cache
                // this source in Live.files, including when duplicating the tab.
                folder.path = target.path;
                let active = w.active;
                w.create_tab(id, Some(folder), win, cx);
                w.bind_session(w.active, target.session, bookmarks, None, cx);
                if active != id {
                    w.select_tab(active, win, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn sudo_password(
        &self,
        target: SudoTarget,
        send: SudoPassword,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let challenge = std::rc::Rc::new(std::cell::Cell::new(Some(send)));
        let field = cx.new(|cx| InputState::new(win, cx).masked(true));
        let focus = field.clone();
        win.on_next_frame(move |win, cx| focus.update(cx, |input, cx| input.focus(win, cx)));
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let target = target.clone();
            let password = field.clone();
            let clear = field.clone();
            let send = challenge.clone();
            let cancel = challenge.clone();
            dialog
                .confirm()
                .title(label("sudo.password"))
                .description(format!(
                    "{}\n{}",
                    target.session.title,
                    label("sudo.password_hint")
                ))
                .child(
                    Input::new(&field)
                        .id("sudo-password")
                        .aria_label(label("sudo.password")),
                )
                .footer(buttons("sudo.files_confirm").ok_variant(ButtonVariant::Danger))
                .on_ok(move |_, win, cx| {
                    let secret = Zeroizing::new(password.read(cx).value().to_string());
                    if secret.is_empty() {
                        password.update(cx, |input, cx| input.focus(win, cx));
                        return false;
                    }
                    if let Some(send) = send.take() {
                        let _ = owner.update(cx, |w, cx| {
                            w.start_sudo(target.clone(), Some((send, secret)), win, cx)
                        });
                    }
                    true
                })
                .on_close(move |_, win, cx| {
                    drop(cancel.take());
                    clear.update(cx, |input, cx| input.set_value("", win, cx));
                })
        });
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
            self.notice = Some(label("transfer.continues"));
        }
        cx.notify();
    }
}
