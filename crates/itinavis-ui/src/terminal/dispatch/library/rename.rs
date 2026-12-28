use super::*;
use std::time::Duration;

pub(super) struct Rename {
    pub(super) key: CommandKey,
    input: Entity<InputState>,
    _events: Subscription,
}

impl Library {
    pub(super) fn name_label(
        &self,
        key: &CommandKey,
        title: String,
        selected: bool,
        cx: &Context<Self>,
    ) -> Div {
        let target = key.clone();
        let name = div()
            .id(SharedString::from(format!("command-name-{}", key.name)))
            .test_support()
            .truncate()
            .child(title)
            .when(
                selected && !key.imported && !self.show_checks && !self.busy,
                |name| {
                    name.on_click(cx.listener(move |s, e: &ClickEvent, win, cx| {
                        s.pending_rename = None;
                        if matches!(e, ClickEvent::Mouse(_))
                            && e.click_count() == 1
                            && e.modifiers() == Modifiers::default()
                            && !cx.has_active_drag()
                        {
                            win.focus(&s.list_focus, cx);
                            let key = target.clone();
                            s.pending_rename = Some(cx.spawn_in(win, async move |s, cx| {
                                cx.background_executor()
                                    .timer(Duration::from_millis(550))
                                    .await;
                                let _ = s.update_in(cx, |s, win, cx| {
                                    if !cx.has_active_drag()
                                        && !win.has_active_dialog(cx)
                                        && s.list_focus.is_focused(win)
                                        && s.marked.is_empty()
                                        && s.selected.as_ref() == Some(&key)
                                        && !s.show_checks
                                    {
                                        s.rename_row(&key, win, cx);
                                    }
                                });
                            }));
                            cx.stop_propagation();
                        }
                    }))
                },
            );
        div().flex().min_w_0().child(name)
    }

    pub(super) fn rename_row(
        &mut self,
        key: &CommandKey,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy
            || self.path.is_none()
            || key.imported
            || !self.saved.ordered().contains(&key.name)
        {
            return;
        }
        if let Some(owner) = self.owner.upgrade() {
            owner.update(cx, |w, cx| {
                w.server_view.commands_visible = true;
                w.expanded = false;
                cx.notify();
            });
        }
        let input = cx.new(|cx| {
            let mut field = InputState::new(win, cx);
            field.set_value(catalog::caption(&key.name).to_owned(), win, cx);
            field.select_all(win, cx);
            field
        });
        let events = cx.subscribe_in(
            &input,
            win,
            |s, _, event: &InputEvent, win, cx| match event {
                InputEvent::PressEnter { .. } => s.finish_rename(true, win, cx),
                InputEvent::Blur => s.finish_rename(false, win, cx),
                _ => {}
            },
        );
        self.clear_marks();
        let query = self.query(cx);
        if !query.is_empty()
            && !self
                .saved
                .get(&key.name)
                .is_some_and(|c| c.matches(&key.name, &query))
        {
            self.filter
                .update(cx, |field, cx| field.set_value("", win, cx));
        }
        self.choose(key.clone(), win, cx);
        self.reveal_command(key, cx);
        self.status = None;
        self.rename = Some(Rename {
            key: key.clone(),
            input: input.clone(),
            _events: events,
        });
        input.update(cx, |input, cx| input.focus(win, cx));
        cx.notify();
    }

    fn finish_rename(&mut self, save: bool, win: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.rename.take() else {
            return;
        };
        self.status = None;
        cx.notify();
        let source = &edit.key.name;
        let name = edit.input.read(cx).value();
        if !save || catalog::caption(source) == name.as_str() {
            if edit.input.focus_handle(cx).is_focused(win) {
                win.focus(&self.list_focus, cx);
            }
            return;
        }
        let dest = format!(
            "{}{}{}",
            catalog::parent(source),
            name,
            if source.ends_with('/') { "/" } else { "" }
        );
        let change = if name.contains('/') || name.is_empty() {
            Err("snippet.invalid_path")
        } else {
            self.saved.rename(source, &dest)
        };
        match change {
            Ok(change) => {
                win.focus(&self.list_focus, cx);
                self.commit_tree(change, win, cx);
            }
            Err(error) => {
                self.status = Some(error);
                self.rename = Some(edit);
            }
        }
    }

    pub(super) fn rename_input(&self, key: &CommandKey, cx: &Context<Self>) -> Option<Div> {
        let edit = self.rename.as_ref().filter(|e| &e.key == key)?;
        Some(
            div()
                .flex_1()
                .min_w_0()
                .capture_action(cx.listener(
                    |s, _: &gpui_kit::component::input::Escape, win, cx| {
                        s.finish_rename(false, win, cx);
                        cx.stop_propagation();
                    },
                ))
                .capture_action(cx.listener(|s, _: &Enter, win, cx| {
                    s.finish_rename(true, win, cx);
                    cx.stop_propagation();
                }))
                .child(
                    Input::new(&edit.input)
                        .small()
                        .id("snippet.rename")
                        .aria_label(label("common.rename")),
                ),
        )
    }
}
