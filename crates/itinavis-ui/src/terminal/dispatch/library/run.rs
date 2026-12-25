//! Explicit runs use the footer's route without replacing a pending draft.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum SavedAction {
    Run,
    Insert,
}

impl Library {
    pub(super) fn use_selected(
        &mut self,
        action: SavedAction,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some((key, command)) = self.selection() else {
            return;
        };
        self.status = self
            .owner
            .update(cx, |w, cx| {
                w.request_saved_command(action, &key.name, command, win, cx)
                    .err()
            })
            .unwrap_or(Some("snippet.cannot_run"));
        cx.notify();
    }
}

impl Workspace {
    fn apply_saved_command(
        &mut self,
        action: SavedAction,
        name: &str,
        text: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        match action {
            SavedAction::Run => self.run_saved_command(name, text, win, cx),
            SavedAction::Insert => self
                .insert_command(&text, win, cx)
                .then_some(())
                .ok_or("terminal.missing"),
        }
    }

    pub(super) fn request_saved_command(
        &mut self,
        action: SavedAction,
        name: &str,
        command: &Command,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let body = command.body();
        if !body.contains(PARAMETER) {
            return self.apply_saved_command(action, name, body.to_owned(), win, cx);
        }
        // An open prompt must not follow a reconnect or a changed set of recipients.
        let target = |w: &Workspace, cx: &App| {
            let pane = w.files.get(&w.active).map(|s| s.pane.entity_id());
            let route = w.command_dispatch.as_ref().map(|form| {
                let bar = form.read(cx);
                (
                    bar.input.entity_id(),
                    bar.selected().map(Recipient::identity).collect::<Vec<_>>(),
                )
            });
            (pane, route)
        };
        let original = std::rc::Rc::new(target(self, cx));
        let body = SharedString::from(body.to_owned());
        let owner = cx.weak_entity();
        let name = SharedString::from(name.to_owned());
        let caption = command.prompt().map_or_else(
            || label("snippet.param"),
            |prompt| format!("{prompt} {PARAMETER}"),
        );
        let submit = match action {
            SavedAction::Run => "snippet.run",
            SavedAction::Insert => "snippet.insert",
        };
        let input = cx.new(|cx| InputState::new(win, cx).placeholder(PARAMETER));
        let focus = input.focus_handle(cx);
        let invalid = cx.new(|_| false);
        win.open_alert_dialog(cx, move |dialog, _, cx| {
            let owner = owner.clone();
            let input = input.clone();
            let invalid = invalid.clone();
            let name = name.clone();
            let body = body.clone();
            let original = original.clone();
            dialog
                .confirm()
                .title(
                    div()
                        .id("snippet.parameter-command")
                        .test_support()
                        .aria_label(name.clone())
                        .child(name.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .id("snippet.prompt-label")
                                .test_support()
                                .text_sm()
                                .aria_label(caption.clone())
                                .child(caption.clone()),
                        )
                        .child(
                            Input::new(&input)
                                .id("snippet.value")
                                .aria_label(caption.clone()),
                        )
                        .when(*invalid.read(cx), |d| {
                            d.child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().danger)
                                    .child(label("snippet.invalid_value")),
                            )
                        }),
                )
                .footer(commands::buttons(submit))
                .on_ok(move |_, win, cx| {
                    let field = input.read(cx);
                    if field.is_composing() {
                        return false;
                    }
                    let Some(text) =
                        expand(&body, &field.value()).filter(|s| store::valid("command", s))
                    else {
                        win.focus(&input.focus_handle(cx), cx);
                        invalid.update(cx, |v, _| *v = true);
                        win.refresh();
                        return false;
                    };
                    // Close this dialog before opening a broadcast confirmation or focusing the draft.
                    let owner = owner.clone();
                    let original = original.clone();
                    let name = name.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            let result = if target(w, cx) == *original {
                                w.apply_saved_command(action, &name, text, win, cx)
                            } else {
                                Err("snippet.cannot_run")
                            };
                            if let Err(message) = result {
                                w.notice = Some(label(message));
                                cx.notify();
                            }
                        });
                    });
                    true
                })
        });
        win.on_next_frame(move |win, cx| win.focus(&focus, cx));
        Ok(())
    }

    fn run_saved_command(
        &mut self,
        name: &str,
        text: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        const UNAVAILABLE: &str = "snippet.cannot_run";
        if !self.settings.command || self.dispatch_blocked(cx) {
            return Err(UNAVAILABLE);
        }
        let Some(form) = self.command_dispatch.clone() else {
            let input = self.file_draft(cx).cloned().ok_or(UNAVAILABLE)?;
            if input.read(cx).is_composing() {
                return Err(UNAVAILABLE);
            }
            if self.active_pane(cx).folder().source.is_remote() {
                // SFTP's Enter prepares a linked SSH draft for review.
                if !input.read(cx).value().is_empty() {
                    return Err("snippet.draft_busy");
                }
                input.update(cx, |field, cx| field.set_value(text.clone(), win, cx));
                self.prepare_ssh_line(self.active, text.into(), win, cx);
                return Ok(());
            }
            return self.run_command(&text, cx).then_some(()).ok_or(UNAVAILABLE);
        };
        let bar = form.read(cx);
        if bar.active != self.active
            || bar.sending()
            || bar.selected().next().is_none()
            || bar.selected().any(|r| r.live(self, cx).is_none())
        {
            return Err(UNAVAILABLE);
        }
        let confirm = self.settings.confirm_saved_broadcast && bar.selected().nth(1).is_some();
        let names = bar.recipients();
        let stagger = self.settings.stagger_commands;
        let active = self.active;
        let recipients: Vec<_> = bar.selected().map(Recipient::identity).collect();
        // Recheck the exact sessions approved by the user. Delivery also
        // validates the owner, encodings and availability before any writes.
        let send = move |cx: &mut App| {
            form.update(cx, |bar, cx| {
                let unchanged = bar
                    .selected()
                    .map(Recipient::identity)
                    .eq(recipients.iter().copied());
                if bar.active != active
                    || bar.sending()
                    || bar.stagger_commands(cx) != stagger
                    || !unchanged
                {
                    bar.error = Some(label(UNAVAILABLE));
                } else {
                    bar.picker = false;
                    bar.error = bar.deliver(Message::Command(&text), cx).err();
                }
                cx.notify();
                bar.error.is_none()
            })
        };
        if !confirm {
            // Release the workspace borrow before Dispatch checks its owner.
            cx.defer(move |cx| {
                send(cx);
            });
            return Ok(());
        }
        let description = format!("{name}\n{} · {names}", label("command.dispatch.recipients"));
        let dont_ask = cx.new(|_| false);
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, _, cx| {
            let send = send.clone();
            let dont_ask = dont_ask.clone();
            let owner = owner.clone();
            dialog
                .confirm()
                .title(label("snippet.confirm_multiple"))
                .description(description.clone())
                .child(commands::dont_ask_again(&dont_ask, cx))
                .footer(commands::buttons("snippet.run"))
                .on_ok(move |_, _, cx| {
                    if send(cx) && *dont_ask.read(cx) {
                        let _ = owner.update(cx, |w, cx| {
                            w.settings.confirm_saved_broadcast = false;
                            w.save_settings(cx);
                        });
                    }
                    true
                })
        });
        Ok(())
    }
}

impl Recipient {
    fn identity(&self) -> (PaneId, EntityId, u64) {
        (self.id, self.shell.entity_id(), self.epoch)
    }
}
