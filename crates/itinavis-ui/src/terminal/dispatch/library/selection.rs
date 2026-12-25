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
        if event.keystroke.key == "delete" && !self.marked.is_empty() && !win.has_active_dialog(cx)
        {
            win.prevent_default();
            cx.stop_propagation();
            self.delete_marked(win, cx);
        }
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

    pub(super) fn selection_bar(&self, query: &str, cx: &Context<Self>) -> Div {
        let count = self.marked.len();
        let unpin = count > 0 && self.marked.iter().all(|n| self.is_pinned(n));
        let pin = label(if unpin {
            "snippet.unpin_toolbar"
        } else {
            "snippet.pin_toolbar"
        });
        let remove = format!("{} ({count}) · Delete", label("snippet.delete"));
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .flex_wrap()
            .on_key_down(cx.listener(Self::selection_key))
            .when(self.show_checks, |d| {
                let matches = self
                    .saved
                    .iter()
                    .filter(|(name, cmd)| cmd.matches(name, query))
                    .map(|(name, _)| name.clone())
                    .collect();
                d.child(self.group_checkbox(
                    "snippet.check-all".into(),
                    label("server.selection.select_all"),
                    matches,
                    cx,
                ))
            })
            .child(
                Button::new("snippet.check-mode")
                    .ghost()
                    .xsmall()
                    .icon(Icon::ListChecks)
                    .selected(self.show_checks)
                    .toggled(self.show_checks)
                    .accessibility_label(label("server.marks"))
                    .tooltip(label("server.marks"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.show_checks = !s.show_checks;
                        if !s.show_checks {
                            s.clear_marks();
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("snippet.count")
                    .test_support()
                    .role(Role::Status)
                    .aria_label(label("snippet.selected").replace("{count}", &count.to_string()))
                    .text_xs()
                    .child(count.to_string()),
            )
            .child(div().flex_1())
            .child(
                Button::new("snippet.clear")
                    .xsmall()
                    .compact()
                    .label(label("server.selection.clear_all"))
                    .disabled(count == 0 || self.busy)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.clear_marks();
                        cx.notify();
                    })),
            )
            .when(count > 0, |d| {
                d.child(
                    Button::new("snippet.pin-marked")
                        .ghost()
                        .xsmall()
                        .icon(if unpin { Icon::PinOff } else { Icon::Pin })
                        .accessibility_label(pin.clone())
                        .tooltip(pin)
                        .disabled(self.busy)
                        .on_click(cx.listener(move |s, _, _, cx| s.pin_marked(unpin, cx))),
                )
            })
            .child(
                Button::new("snippet.delete-marked")
                    .ghost()
                    .xsmall()
                    .icon(Icon::Trash)
                    .accessibility_label(remove.clone())
                    .tooltip(remove)
                    .disabled(count == 0 || self.busy)
                    .on_click(cx.listener(|s, _, win, cx| s.delete_marked(win, cx))),
            )
    }
}
