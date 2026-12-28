use super::*;
use itinavis_ui_components::DropdownMenu;
use sidebar_tree::TreeOrder;

impl CommandKey {
    pub(super) fn folder(&self) -> &str {
        if self.imported {
            ""
        } else if self.name.ends_with('/') {
            &self.name
        } else {
            catalog::parent(&self.name)
        }
    }
}

impl Library {
    pub(super) fn current_key(&self, cx: &App) -> CommandKey {
        self.selected
            .as_ref()
            .filter(|key| {
                let query = self.query(cx);
                query.is_empty()
                    || self
                        .selection()
                        .is_some_and(|(_, cmd)| cmd.matches(&key.name, &query))
            })
            .cloned()
            .unwrap_or(CommandKey {
                name: String::new(),
                imported: false,
            })
    }

    pub(super) fn new_command(
        &mut self,
        key: &CommandKey,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_editor(None, key.folder(), win, cx);
    }

    pub(super) fn new_folder(
        &mut self,
        key: &CommandKey,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = cx.new(|cx| {
            let mut field = InputState::new(win, cx);
            field.set_value(key.folder().to_owned(), win, cx);
            field
        });
        let owner = cx.weak_entity();
        let focus = field.focus_handle(cx);
        let error = cx.new(|_| None::<&'static str>);
        win.open_alert_dialog(cx, move |dialog, _, cx| {
            let field = field.clone();
            let owner = owner.clone();
            let error = error.clone();
            dialog
                .confirm()
                .title(label("snippet.new_folder"))
                .child(
                    Input::new(&field)
                        .id("snippet.folder-path")
                        .aria_label(label("snippet.folder_path")),
                )
                .when_some(*error.read(cx), |d, key| {
                    d.child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().danger)
                            .child(label(key)),
                    )
                })
                .footer(commands::buttons("common.apply"))
                .on_ok(move |_, win, cx| {
                    let name = field.read(cx).value();
                    owner
                        .update(cx, |s, cx| {
                            let path = format!("{name}/");
                            let problem = if !store::valid(&name, "x") {
                                Some("snippet.invalid_path")
                            } else if s.saved.folders().contains(&path) {
                                Some("snippet.exists")
                            } else {
                                None
                            };
                            if problem.is_some() {
                                error.update(cx, |v, _| *v = problem);
                                win.focus(&field.focus_handle(cx), cx);
                                win.refresh();
                                return false;
                            }
                            let mut next = s.saved.clone();
                            next.tree.folders.insert(path.clone());
                            s.commit_tree(
                                catalog::Change {
                                    entries: next,
                                    selected: path,
                                    ..Default::default()
                                },
                                win,
                                cx,
                            );
                            true
                        })
                        .unwrap_or(true)
                })
        });
        win.on_next_frame(move |win, cx| win.focus(&focus, cx));
    }

    pub(super) fn change_order(
        &mut self,
        order: TreeOrder,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut next = self.saved.clone();
        next.set_order(order);
        let mut key = self.current_key(cx);
        if key.imported {
            key.name.clear();
        }
        self.commit_tree(
            catalog::Change {
                entries: next,
                selected: key.name,
                ..Default::default()
            },
            win,
            cx,
        );
    }

    pub(super) fn expand_all(&mut self, expand: bool, cx: &mut Context<Self>) {
        self.collapsed.clear();
        if !expand {
            for (imported, entries) in [(true, &self.imported), (false, &self.saved)] {
                self.collapsed.extend(
                    entries
                        .folders()
                        .into_iter()
                        .map(|name| CommandKey { name, imported }),
                );
            }
            if self
                .selected
                .as_ref()
                .is_some_and(|key| !catalog::parent(&key.name).is_empty())
            {
                self.back_to_list(cx);
            }
        }
        cx.notify();
    }

    pub(super) fn finish_tree_change(
        &mut self,
        name: String,
        renamed: BTreeMap<String, String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !name.is_empty() {
            let query = self.query(cx);
            if !query.is_empty()
                && !self
                    .saved
                    .get(&name)
                    .is_some_and(|cmd| cmd.matches(&name, &query))
            {
                self.filter.update(cx, |f, cx| f.set_value("", win, cx));
            }
            self.choose(
                CommandKey {
                    name,
                    imported: false,
                },
                win,
                cx,
            );
        }
        if renamed.is_empty() {
            self.unpin_deleted(cx);
        } else {
            // Migrate only after the guarded catalog update has succeeded.
            // If writing pins fails, preserve the old file and the error.
            let mut seen = BTreeSet::new();
            let names = self
                .pinned
                .iter()
                .map(|n| renamed.get(n).unwrap_or(n).clone())
                .filter(|n| seen.insert(n.clone()))
                .collect::<Vec<_>>();
            if names != self.pinned {
                self.save_pinned(names, cx);
            }
            self.collapsed = std::mem::take(&mut self.collapsed)
                .into_iter()
                .map(|mut key| {
                    if !key.imported
                        && let Some(path) = renamed.get(&key.name)
                    {
                        key.name.clone_from(path);
                    }
                    key
                })
                .collect();
        }
        if self
            .owner
            .upgrade()
            .is_some_and(|w| w.read(cx).server_view.commands_visible)
        {
            win.focus(&self.list_focus, cx);
        }
    }

    pub(super) fn more_actions(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let key = self.current_key(cx);
        sidebar_tree::action(
            "snippet.more",
            crate::assets::IconName::Ellipsis,
            "snippet.more",
        )
        .disabled(self.busy)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, win, cx| {
            Self::command_menu(&owner, &key, menu, win, cx)
        })
    }

    pub(super) fn library_key(
        &mut self,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if win.has_active_dialog(cx) || self.busy || self.rename.is_some() {
            return;
        }
        let mods = event.keystroke.modifiers;
        if mods.shift {
            return;
        }
        let target = self.current_key(cx);
        match (
            mods.alt,
            mods.control || mods.secondary(cx),
            event.keystroke.key.as_str(),
        ) {
            (true, false, "y") => self.filter.update(cx, |field, cx| {
                field.focus(win, cx);
                field.select_all(win, cx);
            }),
            (true, false, "n") => self.new_command(&target, win, cx),
            (true, true, "f") => self.new_folder(&target, win, cx),
            (false, false, "escape")
                if self.list_focus.is_focused(win)
                    && self.clipboard.as_ref().is_some_and(|clip| clip.cut) =>
            {
                self.clipboard = None;
                self.status = None;
                cx.notify();
            }
            (false, false, "down") if self.filter.focus_handle(cx).is_focused(win) => {
                self.step_row(false, win, cx);
            }
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
    }
}
