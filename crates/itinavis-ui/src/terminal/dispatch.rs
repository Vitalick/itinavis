//! Explicit input to existing terminal sessions. Capturing weak references at
//! dialog creation prevents reconnects and newly opened tabs from joining in.
use super::*;
mod library;
use crate::controls::Checkbox;
use gpui_kit::component::{
    dialog::DialogId,
    input::{Enter, Textarea, TextareaState},
};

struct Recipient {
    id: PaneId,
    group: PaneId,
    visible: bool,
    name: String,
    shell: WeakEntity<Shell>,
    epoch: u64,
    checked: bool,
}

struct Dispatch {
    owner: WeakEntity<Workspace>,
    active: PaneId,
    targets: Vec<Recipient>,
    input: Entity<TextareaState>,
    dialog: Option<DialogId>,
    error: Option<String>,
    switch_enter: bool,
    direct: bool,
    keys: FocusHandle,
}

enum Message<'a> {
    Command(&'a str),
    Draft(&'a str),
    Key(&'a Keystroke),
}

impl Message<'_> {
    fn encode(&self, shell: &Shell) -> Option<Vec<u8>> {
        match self {
            Self::Key(k) => key_bytes(
                k,
                shell.parser.screen().application_cursor(),
                shell.terminal.emulation(),
            ),
            Self::Draft(text) => Some(clipboard_text(text).into_bytes()),
            Self::Command(text) => {
                let mut text = clipboard_text(text).replace('\n', "\r");
                if !text.ends_with('\r') {
                    text.push('\r');
                }
                Some(text.into_bytes())
            }
        }
    }
}

impl Dispatch {
    fn choose(&mut self, select: impl Fn(&Recipient) -> bool, cx: &mut Context<Self>) {
        self.direct = false;
        self.error = None;
        for t in &mut self.targets {
            t.checked = select(t);
        }
        cx.notify();
    }

    fn deliver(&self, message: Message<'_>, cx: &mut Context<Self>) -> Result<(), String> {
        let w = self
            .owner
            .upgrade()
            .ok_or_else(|| label("terminal_missing"))?;
        let mut batch = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for r in self.targets.iter().filter(|r| r.checked) {
            let session = w
                .read(cx)
                .files
                .get(&r.id)
                .and_then(|s| s.shell.as_ref())
                .filter(|s| s.entity_id() == r.shell.entity_id())
                .filter(|s| s.read(cx).epoch == r.epoch && !s.read(cx).locked())
                .filter(|s| !s.read(cx).closed && s.read(cx).terminal.can_send())
                .ok_or_else(|| format!("{} · {}", label("terminal_unavailable"), r.name))?;
            // Duplicated file tabs may share a single SSH terminal.
            if !seen.insert(session.entity_id()) {
                continue;
            }
            let payload = message
                .encode(session.read(cx))
                .ok_or_else(|| label("terminal_unsupported_key"))?;
            batch.push((&r.name, session.clone(), payload));
        }
        if batch.is_empty() {
            return Err(label("terminal_missing"));
        }
        let mut delivered = Vec::new();
        let mut failures = Vec::new();
        for (name, session, data) in batch {
            session.update(cx, |s, cx| {
                s.send(data, cx);
                if let Some(error) = &s.error {
                    failures.push(format!("{name} · {error}"));
                } else {
                    delivered.push(name.as_str());
                }
            });
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "{} ({}) {}\n{}",
                label("terminal_queued"),
                delivered.len(),
                delivered.join(", "),
                failures.join("\n")
            ))
        }
    }

    fn submit(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.direct {
            return true;
        }
        let editor = self.input.read(cx);
        if editor.is_composing() {
            return false;
        }
        let text = editor.value();
        if text.is_empty() {
            return false;
        }
        match self.deliver(Message::Command(&text), cx) {
            Ok(()) => {
                self.forget(win, cx);
                true
            }
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                false
            }
        }
    }

    fn forget(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        // Discard the editor instance with its undo history after delivery.
        let replacement = cx.new(|cx| TextareaState::new(win, cx).rows(4));
        if let Some(r) = self.targets.iter().find(|r| r.id == self.active) {
            let _ = r
                .shell
                .update(cx, |s, _| s.draft = Some(replacement.clone()));
        }
        self.input = replacement;
    }

    fn toggle(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.direct {
            self.direct = false;
            win.focus(&self.input.focus_handle(cx), cx);
        } else {
            let text = self.input.read(cx).value();
            if text.is_empty() {
                self.begin_direct(win, cx);
            } else {
                let names = self
                    .targets
                    .iter()
                    .filter(|r| r.checked)
                    .map(|r| r.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let owner = cx.weak_entity();
                win.open_alert_dialog(cx, move |d, _, _| {
                    let owner = owner.clone();
                    d.confirm()
                        .title(label("terminal_direct"))
                        .child(label("terminal_send_draft"))
                        .child(names.clone())
                        .button_props(commands::buttons("terminal_submit"))
                        .on_ok(move |_, win, cx| {
                            let owner = owner.clone();
                            win.defer(cx, move |win, cx| {
                                let _ = owner.update(cx, |form, cx| form.begin_direct(win, cx));
                            });
                            true
                        })
                });
            }
        }
        cx.notify();
    }

    fn begin_direct(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        if !self.targets.iter().any(|r| r.checked) {
            self.error = Some(label("terminal_missing"));
        } else if !text.is_empty()
            && let Err(error) = self.deliver(Message::Draft(&text), cx)
        {
            self.error = Some(error);
        } else {
            self.forget(win, cx);
            self.error = None;
            self.direct = true;
            win.focus(&self.keys, cx);
        }
        cx.notify();
    }

    fn prepared_key(&mut self, event: &Enter, win: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).is_composing() {
            return;
        }
        cx.stop_propagation();
        if event.secondary != self.switch_enter || event.shift {
            self.input
                .update(cx, |field, cx| field.insert("\n", win, cx));
        } else if self.submit(win, cx)
            && let Some(id) = self.dialog
        {
            win.close_dialog_by_id(id, cx);
        }
    }

    fn direct_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        if matches!(k.key.as_str(), "ctrl" | "alt" | "shift" | "control") {
            return;
        }
        win.prevent_default();
        cx.stop_propagation();
        if k.key == "escape" && !k.modifiers.alt {
            self.toggle(win, cx);
        } else if let Err(error) = self.deliver(Message::Key(k), cx) {
            self.error = Some(error);
            self.direct = false;
            cx.notify();
        }
    }
}

impl Render for Dispatch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.active;
        let count = self.targets.iter().filter(|r| r.checked).count();
        let mut list = div()
            .id("targets")
            .max_h(rems(10.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1();
        let mut previous = None;
        for (i, t) in self.targets.iter().enumerate() {
            if previous != Some(t.group) {
                let group = t.group;
                previous = Some(group);
                list = list.child(
                    Checkbox::new(("group", group))
                        .label(format!("{} {}", label("terminal_group"), group + 1))
                        .checked(
                            self.targets
                                .iter()
                                .filter(|r| r.group == group)
                                .all(|r| r.checked),
                        )
                        .disabled(self.direct)
                        .on_change(cx.listener(move |s, checked: &bool, _, cx| {
                            s.choose(
                                |r| {
                                    if r.group == group {
                                        *checked
                                    } else {
                                        r.checked
                                    }
                                },
                                cx,
                            );
                        })),
                );
            }
            list = list.child(
                div().pl_4().child(
                    Checkbox::new(("destination", i))
                        .label(t.name.clone())
                        .checked(t.checked)
                        .disabled(self.direct)
                        .on_change(cx.listener(move |s, checked: &bool, _, cx| {
                            s.error = None;
                            s.targets[i].checked = *checked;
                            cx.notify();
                        })),
                ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(format!("{} ({count})", label("terminal_recipients")))
                    .child(
                        Button::new("commands-library")
                            .small()
                            .disabled(self.direct)
                            .label(label("snippet_library"))
                            .on_click(cx.listener(Self::library)),
                    )
                    .child(
                        Button::new("active")
                            .small()
                            .label(label("terminal_active"))
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.choose(|r| r.id == active, cx)),
                            ),
                    )
                    .child(
                        Button::new("visible")
                            .small()
                            .label(label("terminal_visible"))
                            .on_click(cx.listener(|s, _, _, cx| s.choose(|r| r.visible, cx))),
                    )
                    .child(
                        Button::new("all")
                            .small()
                            .label(label("terminal_all"))
                            .on_click(cx.listener(|s, _, _, cx| s.choose(|_| true, cx))),
                    ),
            )
            .child(list)
            .when(!self.direct, |d| {
                d.child(
                    div()
                        .capture_action(cx.listener(Self::prepared_key))
                        .child(Textarea::new(&self.input).aria_label(label("terminal_submit"))),
                )
            })
            .when(self.direct, |d| {
                d.child(
                    div()
                        .track_focus(&self.keys)
                        .key_context(INPUT_CONTEXT)
                        .capture_key_down(cx.listener(Self::direct_key))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _, win, cx| win.focus(&s.keys, cx)),
                        )
                        .border_1()
                        .border_color(cx.theme().danger)
                        .p_2()
                        .child(label("terminal_direct_active")),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("direct")
                            .small()
                            .selected(self.direct)
                            .label(label("terminal_direct"))
                            .on_click(cx.listener(|s, _, win, cx| s.toggle(win, cx))),
                    )
                    .when(!self.direct, |d| {
                        d.child(
                            Checkbox::new("switch-enter")
                                .checked(self.switch_enter)
                                .label(label("terminal_switch_enter"))
                                .on_change(cx.listener(|s, value, _, cx| {
                                    s.switch_enter = *value;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(label("terminal_no_secrets"))
            .when_some(self.error.clone(), |d, error| {
                d.child(div().text_color(cx.theme().danger).child(error))
            })
    }
}

impl Workspace {
    pub(crate) fn send_dialog(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let mut targets = Vec::new();
        for (&group, tabs) in &self.groups {
            for &id in &tabs.tabs {
                let slot = &self.files[&id];
                let Some(shell) = slot
                    .shell
                    .as_ref()
                    .filter(|s| !s.read(cx).closed && !s.read(cx).locked())
                else {
                    continue;
                };
                let visible = if self.expanded {
                    id == self.active
                } else if slot.terminal_tab {
                    id == tabs.active && (!self.solo || id == self.active)
                } else {
                    id == self.active && self.mode != view::WorkMode::Files
                };
                let title = &shell.read(cx).title;
                targets.push(Recipient {
                    id,
                    group,
                    visible,
                    name: format!("{} · {title}", id + 1),
                    shell: shell.downgrade(),
                    epoch: shell.read(cx).epoch,
                    checked: id == self.active,
                });
            }
        }
        if targets.is_empty() {
            self.notice = Some(label("terminal_missing"));
            cx.notify();
            return;
        }
        let input = self
            .shell()
            .and_then(|s| s.read(cx).draft.clone())
            .unwrap_or_else(|| cx.new(|cx| TextareaState::new(win, cx).rows(4)));
        if let Some(s) = self.shell() {
            s.update(cx, |s, _| s.draft = Some(input.clone()));
        }
        let owner = cx.weak_entity();
        let form = cx.new(|cx| Dispatch {
            owner,
            active: self.active,
            targets,
            input: input.clone(),
            dialog: None,
            error: None,
            switch_enter: false,
            direct: false,
            keys: cx.focus_handle(),
        });
        let view = form.clone();
        let id = win.open_alert_dialog(cx, move |d, win, cx| {
            let form = view.clone();
            let button = if form.read(cx).direct {
                "close"
            } else {
                "terminal_submit"
            };
            d.confirm()
                .width(win.rem_size() * 38.)
                .title(label("terminal_dispatch"))
                .button_props(commands::buttons(button))
                .child(form.clone())
                .on_ok(move |_, win, cx| form.update(cx, |form, cx| form.submit(win, cx)))
        });
        form.update(cx, |s, _| s.dialog = Some(id));
        win.on_next_frame(move |win, cx| win.focus(&input.focus_handle(cx), cx));
    }
}
