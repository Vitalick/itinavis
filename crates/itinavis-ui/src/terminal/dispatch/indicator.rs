use super::*;
use gpui_kit::component::Icon;

/// Keep the session identity as well as the tab number while a menu is open.
#[derive(PartialEq)]
pub(crate) struct MarkedTerminals(BTreeMap<PaneId, (EntityId, u64)>);

impl MarkedTerminals {
    pub(crate) fn caption(&self, key: &str) -> String {
        format!("{} · {}", label(key), self.0.len())
    }

    pub(super) fn contains(&self, r: &Recipient) -> bool {
        self.0.get(&r.id) == Some(&(r.shell.entity_id(), r.epoch))
    }
}

impl Workspace {
    pub(crate) fn marked_terminals(
        &self,
        group: Option<PaneId>,
        cx: &App,
    ) -> Option<MarkedTerminals> {
        if !self.settings.command || self.dispatch_blocked(cx) {
            return None;
        }
        let mut selected = BTreeMap::new();
        for (&panel, tabs) in &self.groups {
            if group.is_some_and(|id| id != panel) {
                continue;
            }
            for &id in &tabs.marked {
                if let Some(shell) = self.command_session(id, cx) {
                    selected.insert(id, (shell.entity_id(), shell.read(cx).epoch));
                }
            }
        }
        (!selected.is_empty()).then_some(MarkedTerminals(selected))
    }

    pub(crate) fn direct_input_to_selection(
        &mut self,
        group: PaneId,
        selected: &MarkedTerminals,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sending_commands(cx)
            || self.marked_terminals(Some(group), cx).as_ref() != Some(selected)
        {
            return;
        }
        if self.command_dispatch.is_none() {
            self.command_dispatch = self.create_dispatch(true, win, cx);
        }
        let Some(form) = &self.command_dispatch else {
            return;
        };
        let bar = form.read(cx);
        if bar.active != self.active || bar.input.read(cx).is_composing() {
            return;
        }
        let targets = self.recipients(bar.current, cx);
        form.update(cx, |bar, cx| {
            bar.targets = targets;
            bar.choose(|r| selected.contains(r), cx);
            // This action starts forwarding future keys. The draft belongs
            // to the editor and was never submitted by the tab selection.
            bar.picker = false;
            bar.direct = true;
            bar.focus(win, cx);
        });
        cx.notify();
    }

    pub(crate) fn recipient_indicator<T: ParentElement + Styled>(
        &self,
        tab: T,
        id: PaneId,
        preview: bool,
        win: &Window,
        cx: &Context<Self>,
    ) -> T {
        let bar = self.command_dispatch.as_ref().map(|form| form.read(cx));
        let checked = bar.is_some_and(|s| {
            s.selected()
                .any(|r| r.id == id && r.live(self, cx).is_some())
        });
        let live = !preview && checked && bar.is_some_and(|s| s.live(win));
        let enabled = !preview
            && self.settings.command
            && !self.dispatch_blocked(cx)
            && !self.sending_commands(cx)
            && self.command_session(id, cx).is_some();
        let hint = label(if !enabled {
            "terminal.unavailable"
        } else if live {
            "command.dispatch.stop_receiving"
        } else if checked {
            "command.dispatch.remove"
        } else {
            "command.dispatch.add"
        });
        let icon = if live {
            Icon::new(assets::IconName::Keyboard).text_color(cx.theme().link)
        } else if checked {
            Icon::new(assets::IconName::Send).text_color(cx.theme().link)
        } else {
            Icon::new(assets::IconName::SquareTerminal).text_color(cx.theme().muted_foreground)
        };
        let button = Button::new(("tab-recipient", id))
            .xsmall()
            .compact()
            .ghost()
            .icon(icon)
            .selected(live)
            .disabled(!enabled)
            .accessibility_label(hint.clone())
            .tooltip(hint)
            .on_mouse_down(MouseButton::Left, |_, win, cx| {
                win.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |w, _, win, cx| {
                cx.stop_propagation();
                w.toggle_recipient(id, win, cx);
            }));
        if live {
            tab.bg(cx.theme().primary.opacity(0.24))
                .border_color(cx.theme().primary)
                .child(
                    div()
                        .id(("tab-receiving", id))
                        .test_support()
                        .flex_none()
                        .child(button),
                )
        } else if checked {
            tab.child(
                div()
                    .id(("tab-command-target", id))
                    .test_support()
                    .flex_none()
                    .child(button),
            )
        } else {
            tab.child(button)
        }
    }

    fn toggle_recipient(&mut self, id: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        if self.sending_commands(cx)
            || self.dispatch_blocked(cx)
            || self.command_session(id, cx).is_none()
        {
            return;
        }
        let existing = self.command_dispatch.is_some();
        if !existing {
            self.command_dispatch = self.create_dispatch(true, win, cx);
        }
        let Some(form) = self.command_dispatch.clone() else {
            return;
        };
        let targets = self.recipients(form.read(cx).current, cx);
        form.update(cx, |bar, cx| {
            bar.sync_targets(targets);
            bar.picker = false;
            bar.choose(
                |r| {
                    if existing {
                        r.checked ^ (r.id == id)
                    } else {
                        r.id == id
                    }
                },
                cx,
            );
        });
    }
}

impl Dispatch {
    pub(super) fn live(&self, win: &Window) -> bool {
        self.direct && !self.picker && !self.sending() && self.keys.is_focused(win)
    }
}
