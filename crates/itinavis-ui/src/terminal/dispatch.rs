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
    preview: String,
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
        self.preview.clear();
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
        let message = if direct {
            Message::Draft(&text)
        } else {
            Message::Command(&text)
        };
        if let Err(error) = self.deliver(message, cx) {
            self.error = Some(error);
            self.preview.clear();
            self.direct = false;
        } else {
            self.error = None;
            self.direct = direct;
            self.preview.clear();
            if direct {
                self.preview
                    .push_str(text.rsplit(['\n', '\r']).next().unwrap_or_default());
                self.trim_preview();
            }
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
            self.preview.clear();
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
        } else {
            // Only echo our own recent printable keys. A terminal may have
            // different prompt contents, history or completion results.
            match k.key.as_str() {
                "backspace" if !k.modifiers.control && !k.modifiers.alt => {
                    self.preview.pop();
                }
                _ if k.modifiers.alt || k.modifiers.control => self.preview.clear(),
                "space" => self.preview.push(' '),
                key => {
                    let text = k.key_char.as_deref().unwrap_or(key);
                    if (k.key_char.is_some() || key.chars().count() == 1)
                        && !text.contains(char::is_control)
                    {
                        self.preview.push_str(text);
                    } else {
                        self.preview.clear();
                    }
                }
            }
            self.trim_preview();
            cx.notify();
        }
    }

    fn trim_preview(&mut self) {
        if self.preview.len() > 512 {
            let from = self.preview.ceil_char_boundary(self.preview.len() - 512);
            self.preview.drain(..from);
        }
    }
}
