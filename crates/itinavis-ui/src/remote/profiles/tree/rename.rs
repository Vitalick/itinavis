use super::*;
use std::time::Duration;

pub(super) struct Rename {
    pub(super) target: Target,
    pub(super) field: Field,
    _events: Subscription,
}

impl Manager {
    pub(super) fn schedule_rename(
        &mut self,
        target: Target,
        event: &ClickEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.server_context.pending_rename = None;
        if !matches!(event, ClickEvent::Mouse(_))
            || event.click_count() != 1
            || event.modifiers() != Modifiers::default()
            || cx.has_active_drag()
        {
            return;
        }
        let focus = win.focused(cx);
        // Wait until a second click can no longer be confused with editing.
        self.server_context.pending_rename = Some(cx.spawn_in(win, async move |m, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(550))
                .await;
            let _ = m.update_in(cx, |m, win, cx| {
                if !cx.has_active_drag()
                    && win.focused(cx) == focus
                    && m.store.read(cx).mark_count() == 0
                    && m.visible_target(cx).as_ref() == Some(&target)
                {
                    m.rename_row(target, win, cx);
                }
            });
        }));
    }

    pub(super) fn rename_row(&mut self, target: Target, win: &mut Window, cx: &mut Context<Self>) {
        let s = self.store.read(cx);
        if s.busy || s.path.is_none() {
            return;
        }
        let name = match &target {
            Target::Profile(id) => {
                let Some(p) = s.data.profile(*id) else { return };
                p.name.clone()
            }
            Target::Group(path) => path.rsplit('/').next().unwrap_or(path).to_owned(),
            _ => return,
        };
        let field = selected_input(name, win, cx);
        let events = cx.subscribe_in(
            &field,
            win,
            |m, _, event: &InputEvent, win, cx| match event {
                InputEvent::PressEnter { .. } => m.finish_rename(true, win, cx),
                InputEvent::Blur => m.finish_rename(false, win, cx),
                _ => {}
            },
        );
        self.error = None;
        self.server_context.rename = Some(Rename {
            target,
            field: field.clone(),
            _events: events,
        });
        field.update(cx, |input, cx| input.focus(win, cx));
        cx.notify();
    }

    pub(super) fn finish_rename(&mut self, save: bool, win: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.server_context.rename.take() else {
            return;
        };
        self.error = None;
        cx.notify();
        if !save {
            if edit.field.focus_handle(cx).is_focused(win) {
                self.tree_focus.focus(win, cx);
            }
            return;
        }
        let name = text(&edit.field, cx);
        let mut next = self.store.read(cx).data.clone();
        let result = match &edit.target {
            Target::Profile(id) => {
                let Some(p) = next.profiles.iter_mut().find(|p| p.id == *id) else {
                    return;
                };
                if p.name == name {
                    self.tree_focus.focus(win, cx);
                    return;
                }
                p.name = name;
                next.validate()
            }
            Target::Group(path) => {
                let new = movement::join(movement::parent(path), &name);
                if new == *path {
                    self.tree_focus.focus(win, cx);
                    return;
                }
                if name.contains('/') || name.is_empty() {
                    Err("server.groups.error")
                } else {
                    next.rename_group(path, &new)
                }
            }
            _ => return,
        };
        match result {
            Ok(()) => {
                self.tree_focus.focus(win, cx);
                self.persist(next, None, win, cx)
            }
            Err(key) => {
                self.error = Some(key);
                self.server_context.rename = Some(edit);
            }
        }
    }

    pub(super) fn rename_input(&self, target: &Target, cx: &Context<Self>) -> Option<AnyElement> {
        let edit = self
            .server_context
            .rename
            .as_ref()
            .filter(|e| e.target == *target)?;
        Some(
            div()
                .flex_1()
                .min_w_0()
                .capture_action(cx.listener(
                    |m, _: &gpui_kit::component::input::Escape, win, cx| {
                        m.finish_rename(false, win, cx);
                        cx.stop_propagation();
                    },
                ))
                .capture_action(
                    cx.listener(|m, _: &gpui_kit::component::input::Enter, win, cx| {
                        m.finish_rename(true, win, cx);
                        cx.stop_propagation();
                    }),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    Input::new(&edit.field)
                        .id("server-rename")
                        .small()
                        .aria_label(label("common.rename")),
                )
                .into_any_element(),
        )
    }
}

pub(super) fn selected_input(value: String, win: &mut Window, cx: &mut App) -> Field {
    cx.new(|cx| {
        let mut field = InputState::new(win, cx);
        field.set_value(value, win, cx);
        field.select_all(win, cx);
        field
    })
}
