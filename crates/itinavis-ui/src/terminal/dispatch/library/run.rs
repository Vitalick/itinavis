//! Explicit runs use the footer's route without replacing a pending draft.
use super::*;

impl Library {
    pub(super) fn run_selected(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.focus_missing_parameter(win, cx) {
            return;
        }
        let Some((key, command)) = self.selection() else {
            return;
        };
        let Some(text) = expand(command.body(), &self.variable.read(cx).value())
            .filter(|s| store::valid("command", s))
        else {
            self.status = Some("snippet.invalid");
            cx.notify();
            return;
        };
        self.status = self
            .owner
            .update(cx, |w, cx| {
                w.run_saved_command(&key.name, text, win, cx).err()
            })
            .unwrap_or(Some("snippet.cannot_run"));
        cx.notify();
    }
}

impl Workspace {
    pub(super) fn run_saved_command(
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
        let serial = bar.serial;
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
                if bar.active != active || bar.sending() || bar.serial != serial || !unchanged {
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
