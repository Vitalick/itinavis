//! Only the shared command bar can target several sessions. A terminal's
//! normal keyboard handler never reads recipients or forwards a second copy.
use super::*;
use gpui_kit::component::input::{Enter, TextareaState};
use std::collections::VecDeque;

mod delivery;
mod indicator;
mod library;
pub(crate) use library::Library;
mod recipients;
mod row;
mod targets;
use delivery::{Message, Packet};
use targets::Recipient;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecipientMode {
    Active,
    Visible,
    Manual,
}

pub(crate) struct Dispatch {
    owner: WeakEntity<Workspace>,
    active: PaneId,
    pane_order: Vec<PaneId>,
    // The session owning the draft can stay put when a pane move changes focus.
    current: Option<PaneId>,
    targets: Vec<Recipient>,
    mode: RecipientMode,
    input: Entity<TextareaState>,
    error: Option<String>,
    manual: bool,
    picker: bool,
    picker_focus: FocusHandle,
    collapsed_panes: std::collections::BTreeSet<PaneId>,
    picker_x: Option<Pixels>,
    switch_enter: bool,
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
    fn stagger_commands(&self, cx: &App) -> bool {
        self.owner
            .upgrade()
            .is_some_and(|owner| owner.read(cx).settings.stagger_commands)
    }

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
        self.error = None;
        self.mode = RecipientMode::Manual;
        for t in &mut self.targets {
            t.checked = select(t);
        }
        cx.notify();
    }

    fn choose_active(&mut self, id: PaneId, cx: &mut Context<Self>) {
        if self.sending() {
            return;
        }
        self.choose(|r| r.id == id, cx);
        self.mode = RecipientMode::Active;
    }

    fn choose_visible(&mut self, cx: &mut Context<Self>) {
        if self.sending() {
            return;
        }
        self.choose(|r| r.visible, cx);
        self.mode = RecipientMode::Visible;
    }

    fn set_recipients(
        &mut self,
        matches: impl Fn(&Recipient) -> bool,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        // The first manual pick replaces the default. Subsequent picks are additive.
        let extend = self.mode != RecipientMode::Active;
        self.choose(
            |r| {
                if matches(r) {
                    checked
                } else {
                    extend && r.checked
                }
            },
            cx,
        );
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
            self.focus(win, cx);
            cx.notify();
            return;
        }
        if !direct && text.is_empty() {
            return;
        }
        let message = if direct {
            Message::Draft(&text)
        } else {
            Message::Command(&text)
        };
        if let Err(error) = self.deliver(message, cx) {
            self.error = Some(error);
            self.direct = false;
        } else {
            self.error = None;
            self.direct = direct;
            self.picker = false;
            self.forget(win, cx);
        }
        self.focus(win, cx);
        cx.notify();
    }

    fn focus(&self, win: &mut Window, cx: &mut App) {
        if self.picker {
            win.focus(&self.picker_focus, cx);
        } else if self.direct {
            win.focus(&self.keys, cx);
        } else {
            win.focus(&self.input.focus_handle(cx), cx);
        }
    }

    fn toggle(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.direct {
            self.direct = false;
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
        if self.picker {
            if k.key == "escape" {
                self.toggle_picker(win, cx);
            }
        } else if k.key == "escape" && !k.modifiers.alt {
            self.toggle(win, cx);
        } else if !self.sending()
            && let Err(error) = self.deliver(Message::Key(k), cx)
        {
            self.error = Some(error);
            if self.selected().next().is_some() {
                self.toggle(win, cx);
            } else {
                self.picker = true;
                cx.notify();
            }
        }
    }
}
