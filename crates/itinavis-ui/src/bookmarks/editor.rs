use super::*;

struct Editor {
    item: Bookmark,
    name: Entity<InputState>,
    group: Entity<InputState>,
    error: bool,
}

impl Editor {
    fn value(&mut self, cx: &mut Context<Self>) -> Option<Bookmark> {
        let updated = Bookmark {
            name: self.name.read(cx).value().trim().to_owned(),
            group: self.group.read(cx).value().trim().to_owned(),
            path: self.item.path.clone(),
        };
        self.error = !updated.valid_labels();
        cx.notify();
        (!self.error).then_some(updated)
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = |key: &'static str, input: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(label(key))
                .child(Input::new(input).small().id(key).aria_label(label(key)))
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_middle()
                    .child(self.item.path.clone()),
            )
            .child(field("bookmarks.name", &self.name))
            .child(field("bookmarks.group", &self.group))
            .child(
                div()
                    .text_color(if self.error {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(label(if self.error {
                        "bookmarks.error"
                    } else {
                        "bookmarks.group_hint"
                    })),
            )
    }
}

impl BookmarkList {
    pub(super) fn edit(&self, index: usize, win: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.paths.get(index).cloned() else {
            return;
        };
        if self.busy {
            return;
        }
        let name = cx.new(|cx| InputState::new(win, cx).default_value(item.name.clone()));
        let group = cx.new(|cx| InputState::new(win, cx).default_value(item.group.clone()));
        let focus = name.clone();
        let form = cx.new(|_| Editor {
            item,
            name,
            group,
            error: false,
        });
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |d, _, _| {
            let owner = owner.clone();
            let form = form.clone();
            d.confirm()
                .title(label("bookmarks.edit"))
                .footer(commands::buttons("common.apply"))
                .child(form.clone())
                .on_ok(move |_, _, cx| {
                    let Some(updated) = form.update(cx, |form, cx| form.value(cx)) else {
                        return false;
                    };
                    let _ = owner.update(cx, |list, cx| {
                        if list
                            .paths
                            .get(index)
                            .is_some_and(|b| b.path == updated.path && b != &updated)
                        {
                            let mut paths = list.paths.clone();
                            paths[index] = updated;
                            list.moved_to = Some(index);
                            list.change(paths, cx);
                        }
                    });
                    true
                })
        });
        win.on_next_frame(move |win, cx| {
            focus.update(cx, |field, cx| {
                field.focus(win, cx);
                field.select_all(win, cx);
            })
        });
    }
}
