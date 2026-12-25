use super::*;
use gpui_kit::component::{Icon, scroll::ScrollableElement};

type CommandAction = fn(&mut Library, &CommandKey, &mut Window, &mut Context<Library>);

struct CommandRow {
    depth: usize,
    key: CommandKey,
    kind: CommandRowKind,
}

enum CommandRowKind {
    Folder { expanded: bool },
    Command { show_path: bool },
}

impl Command {
    pub(super) fn matches(&self, name: &str, query: &str) -> bool {
        query.is_empty()
            || name.to_lowercase().contains(query)
            || self.body().to_lowercase().contains(query)
    }
}

impl Library {
    pub(super) fn query(&self, cx: &App) -> String {
        self.filter.read(cx).value().trim().to_lowercase()
    }

    pub(super) fn reveal_selection(&mut self, cx: &App) {
        if let Some(key) = self.selected.clone() {
            self.reveal_command(&key, cx);
        }
    }

    pub(super) fn reveal_command(&mut self, key: &CommandKey, cx: &App) {
        let query = self.query(cx);
        if query.is_empty() {
            for (end, _) in key.name.match_indices('/') {
                self.collapsed.remove(&CommandKey {
                    name: key.name[..end].to_owned(),
                    imported: key.imported,
                });
            }
        }
        if let Some(ix) = self
            .command_rows(&query)
            .iter()
            .position(|row| matches!(row.kind, CommandRowKind::Command { .. }) && row.key == *key)
        {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Center);
        }
    }

    pub(super) fn visible_saved_names(&self, cx: &App) -> Vec<String> {
        self.command_rows(&self.query(cx))
            .into_iter()
            .filter(|row| !row.key.imported && matches!(row.kind, CommandRowKind::Command { .. }))
            .map(|row| row.key.name)
            .collect()
    }

    fn command_rows(&self, query: &str) -> Vec<CommandRow> {
        let mut rows = vec![];
        let mut folders = BTreeSet::new();
        // Search results carry their own paths, even when the parent is collapsed or offscreen.
        let show_path = !query.is_empty();
        let entries = [(true, &self.imported), (false, &self.saved)]
            .into_iter()
            .flat_map(|(imported, map)| {
                // A long expanded folder must not bury commands that have no folder.
                let root = map.iter().filter(|(name, _)| !name.contains('/'));
                let nested = map.iter().filter(|(name, _)| name.contains('/'));
                root.chain(nested).map(move |(n, b)| (imported, n, b))
            })
            .filter(|(_, name, command)| command.matches(name, query));
        'commands: for (imported, name, _) in entries {
            let mut depth = 0;
            if !show_path {
                for (end, _) in name.match_indices('/') {
                    let key = CommandKey {
                        imported,
                        name: name[..end].to_owned(),
                    };
                    let expanded = !self.collapsed.contains(&key);
                    if folders.insert((imported, &name[..end])) {
                        rows.push(CommandRow {
                            depth,
                            key,
                            kind: CommandRowKind::Folder { expanded },
                        });
                    }
                    if !expanded {
                        continue 'commands;
                    }
                    depth += 1;
                }
            }
            rows.push(CommandRow {
                depth,
                key: CommandKey {
                    imported,
                    name: name.clone(),
                },
                kind: CommandRowKind::Command { show_path },
            });
        }
        rows
    }

    fn command_row(
        &self,
        row: &CommandRow,
        branch: &sidebar_tree::Branch,
        cx: &Context<Self>,
    ) -> Div {
        let key = row.key.clone();
        let source = if key.imported { "imported" } else { "saved" };
        let name = &row.key.name;
        let title = name.rsplit('/').next().unwrap();
        let folder = matches!(row.kind, CommandRowKind::Folder { .. });
        let marked = !key.imported
            && if folder {
                let prefix = format!("{name}/");
                !self.marked.is_empty()
                    && self
                        .saved
                        .range(prefix.clone()..)
                        .take_while(|(path, _)| path.starts_with(&prefix))
                        .all(|(path, _)| self.marked.contains(path))
            } else {
                self.marked.contains(name)
            };
        let selected =
            marked || (!folder && self.marked.is_empty() && self.selected.as_ref() == Some(&key));
        let button = match row.kind {
            CommandRowKind::Folder { expanded } => {
                Button::new(SharedString::from(format!("{source}-folder-{name}")))
                    .aria_expanded(expanded)
                    .child(sidebar_tree::folder(expanded, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(key.caption(title)),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if !s.collapsed.remove(&key) {
                            s.collapsed.insert(key.clone());
                        }
                        cx.notify();
                    }))
            }
            CommandRowKind::Command { show_path } => {
                let caption = key.caption(if show_path { name } else { title });
                Button::new(SharedString::from(format!("{source}-command-{name}")))
                    .toggled(selected)
                    .child(sidebar_tree::leaf(true, cx))
                    .child(div().flex_1().min_w_0().truncate().child(caption))
                    .when(!key.imported && self.is_pinned(name), |b| {
                        b.child(Icon::new(crate::assets::IconName::Pin).xsmall())
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(move |s, event: &ClickEvent, win, cx| {
                        let mods = event.modifiers();
                        if !key.imported
                            && (s.show_checks || mods.shift || mods.control || mods.secondary(cx))
                        {
                            if event.click_count() == 1 {
                                s.mark_command(&key.name, mods.shift, win, cx);
                            }
                            return;
                        }
                        s.clear_marks();
                        if !key.imported {
                            s.range_start = Some(key.name.clone());
                        }
                        s.choose(key.clone(), win, cx);
                        if event.click_count() == 2 {
                            s.use_selected(SavedAction::Run, win, cx);
                        }
                    }))
            }
        };
        let button = button
            .xsmall()
            .h(rems(1.5))
            .when(folder, |b| b.font_weight(FontWeight::SEMIBOLD))
            .ghost()
            .w_full()
            .px_0()
            .tooltip(row.key.caption(name))
            .accessibility_label(row.key.caption(name));
        let line = div()
            .w_full()
            .relative()
            .pl(branch.indent())
            .child(branch.guides(cx));
        let wrap = |body: AnyElement| {
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_1()
                .min_w_0()
                .rounded_sm()
                .px_1()
                .when(selected, |d| d.bg(cx.theme().list_active))
                .when(self.show_checks && !row.key.imported, |d| {
                    d.child(self.row_checkbox(name, folder, cx))
                })
                .child(div().min_w_0().flex_1().child(body))
        };
        if self.busy || matches!(row.kind, CommandRowKind::Folder { .. }) {
            return wrap(line.child(button).into_any_element());
        }
        let owner = cx.weak_entity();
        let key = row.key.clone();
        let pinned = self.is_pinned(name);
        wrap(
            line.child(button.context_menu(move |menu, _, cx| {
                let action = |title: &str, execute: CommandAction| {
                    let owner = owner.clone();
                    let key = key.clone();
                    PopupMenuItem::new(label(title)).on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |s, cx| execute(s, &key, win, cx));
                    })
                };
                let workspace = owner
                    .upgrade()
                    .and_then(|view| view.read(cx).owner.upgrade());
                let can_insert = workspace
                    .as_ref()
                    .is_some_and(|w| w.read(cx).command_insert_target(cx).is_some());
                let menu = menu.item(
                    action("snippet.run", |s, key, win, cx| {
                        s.choose(key.clone(), win, cx);
                        s.use_selected(SavedAction::Run, win, cx);
                    })
                    .disabled(
                        workspace
                            .as_ref()
                            .is_none_or(|w| w.read(cx).files.is_empty()),
                    )
                    .icon(crate::assets::IconName::SquarePlay),
                );
                let menu = if key.imported {
                    menu
                } else {
                    menu.item(
                        action(
                            if pinned {
                                "snippet.unpin_toolbar"
                            } else {
                                "snippet.pin_toolbar"
                            },
                            |s, key, _, cx| s.toggle_pinned(&key.name, cx),
                        )
                        .icon(crate::assets::IconName::Pin),
                    )
                };
                let menu = menu
                    .item(
                        action("snippet.insert", |s, key, win, cx| {
                            s.choose(key.clone(), win, cx);
                            s.use_selected(SavedAction::Insert, win, cx);
                        })
                        .disabled(!can_insert),
                    )
                    .separator()
                    .item(
                        action("snippet.edit", |s, key, win, cx| {
                            s.edit_command(Some(key.clone()), win, cx)
                        })
                        .icon(crate::assets::IconName::Pencil),
                    );
                if key.imported {
                    menu
                } else {
                    menu.item(action("snippet.delete", Self::delete_command))
                }
            }))
            .into_any_element(),
        )
    }

    pub(super) fn heading_actions(&self, cx: &Context<Self>) -> Div {
        use crate::assets::IconName;
        use crate::sidebar_tree::action;
        sidebar_tree::heading_actions(cx)
            .child(
                action("snippet.new", IconName::Plus, "snippet.new")
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, win, cx| s.edit_command(None, win, cx))),
            )
            .child(
                action("snippet.import", IconName::FileInput, "snippet.import")
                    .disabled(self.busy)
                    .on_click(cx.listener(Self::import)),
            )
            .child(
                action("snippet-refresh", IconName::RefreshCw, "common.refresh")
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.busy = true;
                        Self::reload(cx);
                        cx.notify();
                    })),
            )
    }

    pub(super) fn command_list(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let query = self.query(cx);
        let rows = self.command_rows(&query);
        let list = div()
            .id("library-content")
            .test_support()
            .track_focus(&self.list_focus)
            .on_key_down(cx.listener(Self::selection_key))
            .relative()
            .flex_1()
            .min_h_0()
            .p_1()
            .bg(cx.theme().table)
            .rounded_md()
            .border_1()
            .border_color(cx.theme().table_row_border);
        let list = if rows.is_empty() {
            list.child(
                div()
                    .p_1()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label(if self.busy {
                        "status.loading"
                    } else if query.is_empty() {
                        "snippet.empty"
                    } else {
                        "editor.search.no_matches"
                    })),
            )
        } else {
            // Compute branch endings across the entire tree, then render only visible rows.
            let branches = sidebar_tree::branches(rows.iter().map(|row| row.depth));
            list.child(
                uniform_list(
                    "command-rows",
                    rows.len(),
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|i| s.command_row(&rows[i], &branches[i], cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.scroll)
                .size_full(),
            )
            .vertical_scrollbar(&self.scroll)
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .flex_shrink_0()
                    .items_center()
                    .child(
                        div().min_w_0().flex_1().child(
                            Input::new(&self.filter)
                                .id("snippet.search")
                                .small()
                                .cleanable(true)
                                .aria_label(label("snippet.search")),
                        ),
                    )
                    .child(
                        sidebar_tree::action(
                            "snippet.check-mode",
                            crate::assets::IconName::ListChecks,
                            "server.marks",
                        )
                        .selected(self.show_checks)
                        .toggled(self.show_checks)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.show_checks = !s.show_checks;
                            cx.notify();
                        })),
                    ),
            )
            .child(self.selection_bar(&query, narrow, cx))
            .child(list)
            .when(!self.marked.is_empty(), |d| {
                d.child(self.selection_summary(cx))
            })
            .when_some(
                self.selection()
                    .filter(|(key, command)| command.matches(&key.name, &query)),
                |panel, (key, _)| self.command_preview(panel, key, cx),
            )
    }
}
