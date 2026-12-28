//! The default Run follows the footer. Explicit scopes leave its checks and draft intact.
use super::*;

use sequence::Payload;
use std::time::Duration;

#[derive(Clone)]
pub(super) enum SavedAction {
    Run,
    Insert,
    Active,
    All,
    Visible,
    Groups(BTreeSet<PaneId>),
}

impl Library {
    pub(super) fn send_active(
        &mut self,
        key: &CommandKey,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose(key.clone(), win, cx);
        self.use_selected(SavedAction::Active, win, cx);
    }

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
        command: &Command,
        value: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let text = expand(command.body(), value).ok_or("snippet.invalid_value")?;
        if matches!(action, SavedAction::Insert) {
            return self
                .insert_command(&text, win, cx)
                .then_some(())
                .ok_or("terminal.missing");
        }
        let payload = if command.options().send_string {
            sequence::parse(command.body(), value, || {
                cx.read_from_clipboard()
                    .and_then(|clip| clip.text())
                    .map(|s| clipboard_text(&s))
            })?
        } else {
            Payload::Command(text)
        };
        self.run_saved_command(action, name, payload, win, cx)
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
            return self.apply_saved_command(action, name, command, "", win, cx);
        }
        // An open prompt must not follow a reconnect or a changed set of recipients.
        let target = |w: &Workspace, action: &SavedAction, cx: &App| {
            let pane = w.files.get(&w.active).map(|s| s.pane.entity_id());
            let route = w.visible_dispatch(cx).map(|form| {
                let bar = form.read(cx);
                (
                    bar.input.entity_id(),
                    bar.selected().map(Recipient::identity).collect::<Vec<_>>(),
                )
            });
            (
                pane,
                route,
                w.saved_targets(action, cx)
                    .iter()
                    .map(Recipient::identity)
                    .collect::<Vec<_>>(),
            )
        };
        let original = std::rc::Rc::new(target(self, &action, cx));
        let command = std::rc::Rc::new(command.clone());
        let owner = cx.weak_entity();
        let name = SharedString::from(name.to_owned());
        let caption = command.prompt().map_or_else(
            || label("snippet.param"),
            |prompt| format!("{prompt} {PARAMETER}"),
        );
        let submit = match action {
            SavedAction::Insert => "snippet.insert",
            _ => "snippet.run",
        };
        let input = cx.new(|cx| InputState::new(win, cx).placeholder(PARAMETER));
        let focus = input.focus_handle(cx);
        let invalid = cx.new(|_| false);
        win.open_alert_dialog(cx, move |dialog, _, cx| {
            let owner = owner.clone();
            let input = input.clone();
            let invalid = invalid.clone();
            let name = name.clone();
            let command = command.clone();
            let action = action.clone();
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
                    let value = field.value();
                    if !expand(command.body(), &value).is_some_and(|s| store::valid("command", &s))
                    {
                        win.focus(&input.focus_handle(cx), cx);
                        invalid.update(cx, |v, _| *v = true);
                        win.refresh();
                        return false;
                    };
                    // Close this dialog before opening a broadcast confirmation or focusing the draft.
                    let action = action.clone();
                    let command = command.clone();
                    let owner = owner.clone();
                    let original = original.clone();
                    let name = name.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            let result = if target(w, &action, cx) == *original {
                                w.apply_saved_command(action, &name, &command, &value, win, cx)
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

    fn saved_targets(&self, action: &SavedAction, cx: &App) -> Vec<Recipient> {
        if matches!(action, SavedAction::Run | SavedAction::Insert) {
            return self
                .visible_dispatch(cx)
                .map(|form| form.read(cx).selected().cloned().collect())
                .unwrap_or_default();
        }
        self.recipients(self.current_recipient(cx), cx)
            .into_iter()
            .filter(|r| match action {
                SavedAction::Active => r.checked,
                SavedAction::Visible => r.visible,
                SavedAction::All => true,
                SavedAction::Groups(groups) => groups.contains(&r.group),
                _ => false,
            })
            .collect()
    }

    fn attach_temporary_dispatch(&mut self, form: &Entity<Dispatch>, cx: &mut Context<Self>) {
        let previous = self.command_dispatch.replace(form.clone());
        // Both a synchronous send and the end of a delayed series notify this
        // form. A tab switch may already have removed it.
        cx.observe(form, move |w, form, cx| {
            if w.command_dispatch.as_ref() == Some(&form) && !form.read(cx).sending() {
                w.command_dispatch = previous.clone();
                if let Some(error) = &form.read(cx).error {
                    w.notice = Some(error.clone());
                }
                cx.notify();
            }
        })
        .detach();
    }

    fn run_saved_command(
        &mut self,
        action: SavedAction,
        name: &str,
        payload: Payload,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        const UNAVAILABLE: &str = "snippet.cannot_run";
        if !self.settings.command || self.dispatch_blocked(cx) {
            return Err(UNAVAILABLE);
        }
        if self.sending_commands(cx) {
            return Err(UNAVAILABLE);
        }
        if matches!(action, SavedAction::Run) && self.visible_dispatch(cx).is_none() {
            let Payload::Command(text) = payload else {
                return Err(UNAVAILABLE);
            };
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
        let targets = self.saved_targets(&action, cx);
        if targets.is_empty() || targets.iter().any(|r| r.live(self, cx).is_none()) {
            return Err(UNAVAILABLE);
        }
        // Never promote a hidden terminal draft to the file tab's command bar.
        // Keep the one-shot form detached until the user approves the recipients.
        let original = self.command_dispatch.clone();
        let visible = self.visible_dispatch(cx).cloned();
        let needs_temporary_bar = visible.is_none();
        let form = visible
            .or_else(|| self.create_dispatch(true, win, cx))
            .ok_or(UNAVAILABLE)?;
        let confirm = self.settings.confirm_saved_broadcast && targets.len() > 1;
        let names = targets
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let stagger = self.settings.stagger_commands;
        let active = self.active;
        let owner = cx.weak_entity();
        let payload = std::rc::Rc::new(payload);
        // Recheck the approved sessions after the parameter prompt and confirmation.
        let send = move |cx: &mut App| {
            let accepted = owner.update(cx, |w, cx| {
                let unchanged = w.active == active
                    && w.settings.command
                    && !w.dispatch_blocked(cx)
                    && !w.sending_commands(cx)
                    && w.command_dispatch == original
                    && w.visible_dispatch(cx).is_none() == needs_temporary_bar
                    && w.saved_targets(&action, cx)
                        .iter()
                        .map(Recipient::identity)
                        .eq(targets.iter().map(Recipient::identity));
                if !unchanged {
                    w.notice = Some(label(UNAVAILABLE));
                    cx.notify();
                    return false;
                }
                if needs_temporary_bar {
                    w.attach_temporary_dispatch(&form, cx);
                }
                true
            });
            if !matches!(accepted, Ok(true)) {
                return false;
            }
            form.update(cx, |bar, cx| {
                if bar.active != active || bar.sending() || bar.stagger_commands(cx) != stagger {
                    bar.error = Some(label(UNAVAILABLE));
                } else {
                    bar.picker = false;
                    if needs_temporary_bar {
                        bar.choose(|r| targets.iter().any(|target| target.id == r.id), cx);
                    }
                    let messages = match payload.as_ref() {
                        Payload::Command(text) => vec![(Duration::ZERO, Message::Command(text))],
                        Payload::String(steps) => steps
                            .iter()
                            .map(|(at, text)| (*at, Message::Raw(text)))
                            .collect(),
                    };
                    bar.error = bar.deliver_to(&targets, &messages, stagger, cx).err();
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
    pub(super) fn identity(&self) -> (PaneId, EntityId, u64) {
        (self.id, self.shell.entity_id(), self.epoch)
    }
}
