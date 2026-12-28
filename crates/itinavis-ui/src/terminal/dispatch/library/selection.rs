//! Checkmarks belong to saved paths, independently of the preview and temporary TOML rows.
use super::*;
use crate::{assets::IconName as Icon, controls::Checkbox};

impl Library {
    pub(super) fn clear_marks(&mut self) {
        self.marked.clear();
        self.range_start = None;
    }

    pub(super) fn mark_command(
        &mut self,
        name: &str,
        extend: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || !self.saved.contains_key(name) {
            return;
        }
        self.show_checks = true;
        self.selected = None;
        let mut range = None;
        if extend && let Some(anchor) = &self.range_start {
            let names = self.visible_saved_names(cx);
            if let (Some(a), Some(b)) = (
                names.iter().position(|n| n == anchor),
                names.iter().position(|n| n == name),
            ) {
                range = Some(names[a.min(b)..=a.max(b)].to_vec());
            }
        }
        if let Some(range) = range {
            self.marked.extend(range);
        } else {
            if !self.marked.remove(name) {
                self.marked.insert(name.to_owned());
            }
            self.range_start = Some(name.to_owned());
        }
        win.focus(&self.list_focus, cx);
        cx.notify();
    }

    fn mark_group(
        &mut self,
        names: &[String],
        checked: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.selected = None;
        self.range_start = None;
        for name in names {
            if checked {
                self.marked.insert(name.clone());
            } else {
                self.marked.remove(name);
            }
        }
        win.focus(&self.list_focus, cx);
        cx.notify();
    }

    pub(super) fn selection_key(
        &mut self,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.rename.is_some() || win.has_active_dialog(cx) {
            return;
        }
        let key = &event.keystroke;
        let mods = key.modifiers;
        let target = self.current_key(cx);
        let selected = !target.name.is_empty();
        let tree = self.list_focus.is_focused(win);
        match (
            mods.control || mods.secondary(cx),
            mods.alt,
            mods.shift,
            key.key.as_str(),
        ) {
            (false, false, false, "delete") if !self.marked.is_empty() => {
                self.delete_marked(win, cx)
            }
            (false, false, false, "delete") if selected && tree => {
                self.delete_command(&target, win, cx)
            }
            (false, false, false, "f2") if selected && tree => self.rename_row(&target, win, cx),
            (false, false, false, "up" | "down") if tree => self.step_row(key.key == "up", win, cx),
            (true, false, false, "c" | "x") if tree => self.copy_rows(&target, key.key == "x", cx),
            (true, false, false, "v") if tree => self.paste_rows(target.folder(), win, cx),
            (false, false, false, "enter") if tree && target.name.ends_with('/') => {
                if !self.collapsed.remove(&target) {
                    self.collapsed.insert(target);
                }
                cx.notify();
            }
            (false, false, false, "enter") if tree && selected => {
                self.use_selected(SavedAction::Active, win, cx)
            }
            (false, false, true, "enter") if tree && selected => {
                self.use_selected(SavedAction::All, win, cx)
            }
            (false, true, false, "enter") if selected && self.selection().is_some() => {
                self.edit_command(Some(target), win, cx)
            }
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
    }

    fn group_checkbox(
        &self,
        id: SharedString,
        title: String,
        names: Vec<String>,
        cx: &Context<Self>,
    ) -> Checkbox {
        let count = names.iter().filter(|n| self.marked.contains(*n)).count();
        Checkbox::new(id)
            .accessibility_label(title)
            .checked(count > 0 && count == names.len())
            .mixed(count > 0 && count < names.len())
            .disabled(self.busy || names.is_empty())
            .on_change(cx.listener(move |s, on: &bool, win, cx| s.mark_group(&names, *on, win, cx)))
    }

    pub(super) fn row_checkbox(&self, name: &str, folder: bool, cx: &Context<Self>) -> Checkbox {
        if folder {
            let prefix = format!("{name}/");
            let names = self
                .saved
                .range(prefix.clone()..)
                .take_while(|(path, _)| path.starts_with(&prefix))
                .map(|(path, _)| path.clone())
                .collect();
            self.group_checkbox(format!("check-folder-{name}").into(), prefix, names, cx)
        } else {
            let path = name.to_owned();
            Checkbox::new(SharedString::from(format!("check-command-{name}")))
                .checked(self.marked.contains(name))
                .accessibility_label(path.clone())
                .disabled(self.busy)
                .on_change(cx.listener(move |s, _, win, cx| {
                    s.mark_command(&path, win.modifiers().shift, win, cx)
                }))
        }
    }

    fn pin_marked(&mut self, unpin: bool, cx: &mut Context<Self>) {
        let mut names = self.pinned.clone();
        if unpin {
            names.retain(|name| !self.marked.contains(name));
        } else {
            names.extend(
                self.marked
                    .iter()
                    .filter(|name| !self.is_pinned(name))
                    .cloned(),
            );
        }
        self.save_pinned(names, cx);
    }

    fn matching_names<'a>(&'a self, query: &'a str) -> impl Iterator<Item = &'a String> {
        self.saved
            .iter()
            .filter(move |(name, cmd)| cmd.matches(name, query))
            .map(|(name, _)| name)
    }

    pub(super) fn selection_summary(&self, cx: &Context<Self>) -> Div {
        let count = self.marked.len();
        let unpin = count > 0 && self.marked.iter().all(|n| self.is_pinned(n));
        let pin = label(if unpin {
            "snippet.unpin_toolbar"
        } else {
            "snippet.pin_toolbar"
        });
        sidebar_tree::selection_summary(
            "snippet.count",
            label("snippet.selected").replace("{count}", &count.to_string()),
        )
        .on_key_down(cx.listener(Self::selection_key))
        .child(
            Button::new("snippet.pin-marked")
                .ghost()
                .xsmall()
                .icon(if unpin { Icon::PinOff } else { Icon::Pin })
                .accessibility_label(pin.clone())
                .tooltip(pin)
                .disabled(self.busy)
                .on_click(cx.listener(move |s, _, _, cx| s.pin_marked(unpin, cx))),
        )
    }

    pub(super) fn selection_bar(&self, query: &str, narrow: bool, cx: &Context<Self>) -> Div {
        let count = self.marked.len();
        let can_select = self
            .matching_names(query)
            .any(|name| !self.marked.contains(name));
        let current = self.current_key(cx);
        let can_edit = !current.imported && !current.name.is_empty();
        let remove = format!(
            "{} · {}",
            label("snippet.delete"),
            itinavis::shortcut("Delete")
        );
        let controls =
            sidebar_tree::selection_controls()
                .when(self.show_checks, |d| {
                    let matches = self.matching_names(query).cloned().collect();
                    d.pl_1().child(self.group_checkbox(
                        "snippet.check-all".into(),
                        label("common.select_all"),
                        matches,
                        cx,
                    ))
                })
                .child({
                    let select = Button::new("snippet.select-all")
                        .disabled(self.busy || !can_select)
                        .on_click(cx.listener(|s, _, win, cx| {
                            let names = s.matching_names(&s.query(cx)).cloned().collect::<Vec<_>>();
                            s.show_checks = true;
                            s.mark_group(&names, true, win, cx);
                        }));
                    let clear = Button::new("snippet.clear")
                        .disabled(count == 0 || self.busy)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.clear_marks();
                            cx.notify();
                        }));
                    container_query(move |size, win, _| {
                        div().size_full().flex().items_center().child(
                            sidebar_tree::selection_actions(
                                "snippet.selection-actions",
                                select,
                                clear,
                                size.width < win.rem_size() * 16.,
                            ),
                        )
                    })
                    .h(rems(1.5))
                    .flex_1()
                    .min_w_0()
                });
        sidebar_tree::selection_bar()
            .on_key_down(cx.listener(Self::selection_key))
            .child(controls)
            .when(!narrow, |d| {
                let action = |id, icon, key, keys| {
                    sidebar_tree::action(id, icon, key).tooltip(format!(
                        "{} · {}",
                        label(key),
                        itinavis::shortcut(keys)
                    ))
                };
                d.child(
                    action("snippet.cut", Icon::Scissors, "snippet.cut", "Ctrl+X")
                        .disabled(self.busy || (!can_edit && count == 0))
                        .on_click(
                            cx.listener(|s, _, _, cx| s.copy_rows(&s.current_key(cx), true, cx)),
                        ),
                )
                .child(
                    action("snippet.copy", Icon::Copy, "snippet.copy", "Ctrl+C")
                        .disabled(self.busy || (!can_edit && count == 0))
                        .on_click(
                            cx.listener(|s, _, _, cx| s.copy_rows(&s.current_key(cx), false, cx)),
                        ),
                )
                .child(
                    action(
                        "snippet.paste",
                        Icon::ClipboardPaste,
                        "snippet.paste",
                        "Ctrl+V",
                    )
                    .disabled(self.busy || self.clipboard.is_none())
                    .on_click(cx.listener(|s, _, win, cx| {
                        s.paste_rows(s.current_key(cx).folder(), win, cx)
                    })),
                )
            })
            .child(
                Button::new("snippet.delete-marked")
                    .ghost()
                    .xsmall()
                    .icon(Icon::Trash)
                    .accessibility_label(remove.clone())
                    .tooltip(remove)
                    .disabled((count == 0 && !can_edit) || self.busy)
                    .on_click(cx.listener(|s, _, win, cx| {
                        if !s.marked.is_empty() {
                            s.delete_marked(win, cx)
                        } else {
                            s.delete_command(&s.current_key(cx), win, cx)
                        }
                    })),
            )
    }
}
