//! Only the shared command bar can target several sessions. A terminal's
//! normal keyboard handler never reads recipients or forwards a second copy.
use super::*;
use gpui_kit::component::input::{Enter, TextareaState};
use std::collections::VecDeque;

mod delivery;
mod library;
pub(crate) use library::Library;
mod row;
mod targets;
use delivery::{Message, Packet};
use targets::Recipient;

pub(crate) struct Dispatch {
    owner: WeakEntity<Workspace>,
    active: PaneId,
    current: Option<PaneId>,
    targets: Vec<Recipient>,
    input: Entity<TextareaState>,
    error: Option<String>,
    manual: bool,
    picker: bool,
    picker_x: Option<Pixels>,
    switch_enter: bool,
    serial: bool,
    armed: bool,
    direct: bool,
    keys: FocusHandle,
    pending: VecDeque<(std::time::Instant, Packet)>,
}

#[derive(Clone, Copy)]
enum Intent {
    Line,
    Direct,
}

impl Dispatch {
    fn new_input(win: &mut Window, cx: &mut Context<TextareaState>) -> TextareaState {
        commands::draft_state(win, cx)
    }

    // Both the buttons and the keyboard/menu routes use this gate. Changing
    // the visible recipients must never hide an already queued delivery.
    fn sending(&self) -> bool {
        !self.pending.is_empty()
    }

    fn choose(&mut self, select: impl Fn(&Recipient) -> bool, cx: &mut Context<Self>) {
        if self.sending() {
            return;
        }
        self.direct = false;
        self.armed = false;
        self.error = None;
        for t in &mut self.targets {
            t.checked = select(t);
        }
        cx.notify();
    }

    fn selected(&self) -> impl Iterator<Item = &Recipient> {
        self.targets.iter().filter(|r| r.checked)
    }

    fn recipients(&self) -> String {
        self.selected()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn audience(&self) -> Vec<(PaneId, EntityId, u64)> {
        self.selected()
            .map(|r| (r.id, r.shell.entity_id(), r.epoch))
            .collect()
    }

    fn forget(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        // Clear undo history too. Never share a draft with a local command.
        let replacement = cx.new(|cx| Self::new_input(win, cx));
        if let Some(r) = self.targets.iter().find(|r| Some(r.id) == self.current) {
            let _ = r.shell.update(cx, |s, _| {
                if s.epoch == r.epoch && !s.locked() {
                    s.draft = Some(replacement.clone());
                }
            });
        }
        self.input = replacement;
    }

    fn request(&mut self, intent: Intent, win: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).is_composing() || self.direct || self.sending() {
            return;
        }
        let text = self.input.read(cx).value();
        let direct = matches!(intent, Intent::Direct);
        let count = self.selected().count();
        if count == 0 {
            self.error = Some(label("terminal.missing"));
            self.picker = true;
            cx.notify();
            return;
        }
        if !direct && text.is_empty() {
            return;
        }
        let confirm_draft = direct && !text.is_empty();
        if !(confirm_draft || (count > 1 && (!self.armed || direct))) {
            self.execute(intent, win, cx);
            return;
        }

        let owner = cx.weak_entity();
        let names = self.recipients();
        let audience = self.audience();
        let serial = self.serial;
        let order = self.order_label();
        let mode = label(if direct {
            "command.dispatch.direct"
        } else {
            "command.dispatch.line"
        });
        win.open_alert_dialog(cx, move |d, _, _| {
            let owner = owner.clone();
            let text = text.clone();
            let names = names.clone();
            let approved = audience.clone();
            d.confirm()
                .title(label(if count > 1 {
                    "command.dispatch.confirm_many"
                } else {
                    "command.dispatch.direct"
                }))
                .footer(commands::buttons(if direct {
                    "command.dispatch.direct"
                } else {
                    "command.dispatch.submit"
                }))
                .child(format!("{mode} · {order}"))
                .child(label("command.dispatch.no_secrets"))
                .child(
                    div()
                        .id("confirm-recipients")
                        .max_h(rems(8.))
                        .overflow_y_scroll()
                        .child(names),
                )
                .when(confirm_draft, |d| {
                    d.child(label("command.dispatch.send_draft"))
                })
                .on_ok(move |_, win, cx| {
                    let owner = owner.clone();
                    let text = text.clone();
                    let approved = approved.clone();
                    // Wait for the confirmation dialog's own focus restoration.
                    win.defer(cx, move |win, cx| {
                        let _ = owner.update(cx, |s, cx| {
                            if s.input.read(cx).value() == text
                                && s.audience() == approved
                                && s.serial == serial
                            {
                                s.execute(intent, win, cx);
                            }
                        });
                    });
                    true
                })
        });
    }

    fn execute(&mut self, intent: Intent, win: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        let direct = matches!(intent, Intent::Direct);
        let message = if direct {
            Message::Draft(&text)
        } else {
            Message::Command(&text)
        };
        if let Err(error) = self.deliver(message, cx) {
            self.error = Some(error);
            self.armed = false;
            self.direct = false;
        } else {
            self.error = None;
            self.direct = direct;
            let armed = self.selected().count() > 1;
            self.armed = armed;
            self.picker = false;
            self.forget(win, cx);
        }
        self.focus(win, cx);
        cx.notify();
    }

    fn focus(&self, win: &mut Window, cx: &mut App) {
        if self.direct {
            win.focus(&self.keys, cx);
        } else {
            win.focus(&self.input.focus_handle(cx), cx);
        }
    }

    fn toggle(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.direct {
            self.direct = false;
            self.armed = false;
            self.focus(win, cx);
            cx.notify();
        } else {
            self.request(Intent::Direct, win, cx);
        }
    }

    fn prepared_key(&mut self, event: &Enter, win: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).is_composing() {
            return;
        }
        cx.stop_propagation();
        if event.secondary != self.switch_enter || event.shift {
            self.input
                .update(cx, |field, cx| field.replace("\n", win, cx));
        } else {
            self.request(Intent::Line, win, cx);
        }
    }

    fn direct_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        if !self.direct || !self.keys.is_focused(win) {
            return;
        }
        // The picker shortcut must never reach an interactive shell as
        // Ctrl+M (carriage return), including while a series is in flight.
        if k.key == "m"
            && k.modifiers.shift
            && !k.modifiers.alt
            && (k.modifiers.control || k.modifiers.secondary(cx))
        {
            win.prevent_default();
            cx.stop_propagation();
            self.toggle_picker(win, cx);
            return;
        }
        if k.modifiers.platform
            || matches!(
                k.key.as_str(),
                "ctrl" | "alt" | "shift" | "control" | "platform"
            )
        {
            return;
        }
        win.prevent_default();
        cx.stop_propagation();
        if k.key == "escape" && !k.modifiers.alt {
            self.toggle(win, cx);
        } else if let Err(error) = self.deliver(Message::Key(k), cx) {
            self.error = Some(error);
            self.toggle(win, cx);
        }
    }
}
