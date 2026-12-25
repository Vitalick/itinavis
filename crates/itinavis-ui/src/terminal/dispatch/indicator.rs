use super::*;
use gpui_kit::component::Icon;

impl Workspace {
    pub(crate) fn recipient_indicator(
        &self,
        id: PaneId,
        preview: bool,
        win: &Window,
        cx: &Context<Self>,
    ) -> Button {
        let bar = self.command_dispatch.as_ref().map(|form| form.read(cx));
        let checked = bar.is_some_and(|s| {
            s.selected()
                .any(|r| r.id == id && r.live(self, cx).is_some())
        });
        let live = checked && bar.is_some_and(|s| s.live(win));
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
            Icon::new(assets::IconName::Keyboard).text_color(cx.theme().danger)
        } else if checked {
            Icon::new(IconName::CircleCheck).text_color(cx.theme().link)
        } else {
            Icon::new(assets::IconName::SquareTerminal).text_color(cx.theme().muted_foreground)
        };
        Button::new(("tab-recipient", id))
            .xsmall()
            .compact()
            .ghost()
            .icon(icon)
            .selected(checked)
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
            }))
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
        self.direct && !self.picker && self.keys.is_focused(win)
    }
}
