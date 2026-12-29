use super::*;
use crate::selection_tree::{self, Item as TreeItem};
use gpui_kit::component::{Icon, scroll::ScrollableElement};
use itinavis_ui_components::DropdownMenu;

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
            || self.options().description.to_lowercase().contains(query)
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
                if end + 1 == key.name.len() {
                    break;
                }
                self.collapsed.remove(&CommandKey {
                    name: key.name[..=end].to_owned(),
                    imported: key.imported,
                });
            }
        }
        if let Some(ix) = self
            .command_rows(&query)
            .iter()
            .position(|row| row.key == *key)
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

    pub(super) fn step_row(&mut self, up: bool, win: &mut Window, cx: &mut Context<Self>) {
        let rows = self.command_rows(&self.query(cx));
        let current = rows
            .iter()
            .position(|row| self.selected.as_ref() == Some(&row.key));
        let at = match (up, current) {
            (true, Some(i)) => i.saturating_sub(1),
            (false, Some(i)) if self.list_focus.is_focused(win) => (i + 1).min(rows.len() - 1),
            (_, Some(i)) => i,
            _ => 0,
        };
        if let Some(row) = rows.get(at) {
            self.clear_marks();
            win.focus(&self.list_focus, cx);
            self.choose(row.key.clone(), win, cx);
        }
    }

    fn command_rows(&self, query: &str) -> Vec<CommandRow> {
        let mut rows = vec![];
        let show_path = !query.is_empty();
        for (imported, entries) in [(true, &self.imported), (false, &self.saved)] {
            let mut hidden: Option<String> = None;
            for name in entries.ordered() {
                if hidden.as_ref().is_some_and(|group| name.starts_with(group)) {
                    continue;
                }
                let folder = name.ends_with('/');
                if show_path
                    && entries
                        .get(&name)
                        .is_none_or(|cmd| !cmd.matches(&name, query))
                {
                    continue;
                }
                let depth = if show_path {
                    0
                } else {
                    catalog::parent(&name).matches('/').count()
                };
                let key = CommandKey { imported, name };
                let kind = if folder {
                    let expanded = !self.collapsed.contains(&key);
                    if !expanded {
                        hidden = Some(key.name.clone());
                    }
                    CommandRowKind::Folder { expanded }
                } else {
                    CommandRowKind::Command { show_path }
                };
                rows.push(CommandRow { depth, key, kind });
            }
        }
        rows
    }

    fn command_row(
        &self,
        row: &CommandRow,
        branch: &selection_tree::Branch,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let key = row.key.clone();
        let source = if key.imported { "imported" } else { "saved" };
        let name = row.key.name.trim_end_matches('/');
        let title = catalog::caption(&row.key.name);
        let folder = matches!(row.kind, CommandRowKind::Folder { .. });
        let marked = !key.imported
            && if folder {
                let prefix = format!("{name}/");
                self.marked.iter().any(|n| n.starts_with(&prefix))
                    && self
                        .saved
                        .range(prefix.clone()..)
                        .take_while(|(path, _)| path.starts_with(&prefix))
                        .all(|(path, _)| self.marked.contains(path))
            } else {
                self.marked.contains(name)
            };
        let selected = marked || (self.marked.is_empty() && self.selected.as_ref() == Some(&key));
        let checkbox =
            (self.show_checks && !row.key.imported).then(|| self.row_checkbox(name, folder, cx));
        let line = selection_tree::row(selected, checkbox, cx)
            .id(SharedString::from(format!(
                "{source}-command-row-{}",
                key.name
            )))
            .h(rems(1.5));
        if let Some(input) = self.rename_input(&key, cx) {
            let item = match row.kind {
                CommandRowKind::Folder { expanded } => TreeItem::Folder { expanded },
                CommandRowKind::Command { .. } => TreeItem::Command,
            };
            return line.child(branch.item(item, input, cx));
        }
        let line = if !key.imported && !self.busy && self.path.is_some() {
            self.draggable(line, &key.name, cx)
        } else {
            line
        };
        let button = match row.kind {
            CommandRowKind::Folder { expanded } => {
                let caption = self.name_label(&key, key.caption(title), selected, cx);
                Button::new(SharedString::from(format!("{source}-folder-{name}")))
                    .aria_expanded(expanded)
                    .child(branch.item(TreeItem::Folder { expanded }, caption, cx))
                    .on_click(cx.listener(move |s, _, win, cx| {
                        s.pending_rename = None;
                        win.focus(&s.list_focus, cx);
                        if !s.show_checks && s.marked.is_empty() {
                            s.choose(key.clone(), win, cx);
                        }
                        if !s.collapsed.remove(&key) {
                            s.collapsed.insert(key.clone());
                        }
                        cx.notify();
                    }))
            }
            CommandRowKind::Command { show_path } => {
                let caption = self.name_label(
                    &key,
                    key.caption(if show_path { name } else { title }),
                    selected,
                    cx,
                );
                let command = if key.imported {
                    &self.imported
                } else {
                    &self.saved
                }
                .get(name);
                Button::new(SharedString::from(format!("{source}-command-{name}")))
                    .when_some(
                        command.and_then(|c| c.tooltip(&key.caption(name))),
                        |b, tip| b.tooltip(tip),
                    )
                    .toggled(selected)
                    .child(branch.item_colored(
                        TreeItem::Command,
                        caption,
                        command.and_then(Command::icon_color),
                        cx,
                    ))
                    .when(!key.imported && self.is_pinned(name), |b| {
                        b.child(Icon::new(crate::assets::IconName::Pin).xsmall())
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(move |s, event: &ClickEvent, win, cx| {
                        let mods = event.modifiers();
                        if event.click_count() != 1 || mods != Modifiers::default() {
                            s.pending_rename = None;
                        }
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
                        win.focus(&s.list_focus, cx);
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
            .ghost()
            .w_full()
            .px_0()
            .when(folder, |b| b.tooltip(row.key.caption(name)))
            .accessibility_label(row.key.caption(name));
        let content = div().min_w_0().flex_1();
        if self.busy || (folder && row.key.imported) {
            return line.child(content.child(button));
        }
        let owner = cx.weak_entity();
        let key = row.key.clone();
        line.child(
            content.child(button.context_menu(move |menu, win, cx| {
                Self::command_menu(&owner, &key, menu, win, cx)
            })),
        )
    }

    pub(super) fn list_actions(&self, cx: &Context<Self>) -> Div {
        use crate::assets::IconName;
        use crate::sidebar_tree::action;
        sidebar_tree::list_actions(cx)
            .child(
                action("snippet.new", IconName::Plus, "snippet.new")
                    .disabled(self.busy)
                    .tooltip(format!(
                        "{} · {}",
                        label("snippet.new_title"),
                        itinavis::shortcut("Alt+N")
                    ))
                    .on_click(
                        cx.listener(|s, _, win, cx| s.new_command(&s.current_key(cx), win, cx)),
                    ),
            )
            .child(
                action(
                    "snippet.new-folder",
                    IconName::FolderPlus,
                    "snippet.new_folder",
                )
                .tooltip(format!(
                    "{} · {}",
                    label("snippet.new_folder"),
                    itinavis::shortcut("Ctrl+Alt+F")
                ))
                .disabled(self.busy || self.path.is_none())
                .on_click(cx.listener(|s, _, win, cx| s.new_folder(&s.current_key(cx), win, cx))),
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

    pub(super) fn command_list(
        &self,
        narrow: bool,
        compact_selection: bool,
        cx: &Context<Self>,
    ) -> Div {
        let owner = cx.weak_entity();
        let order = self.saved.tree.order;
        let query = self.query(cx);
        let rows = self.command_rows(&query);
        let list = selection_tree::list(cx)
            .id("library-content")
            .test_support()
            .when(self.rename.is_none(), |d| d.key_context("CommandTree"))
            .track_focus(&self.list_focus)
            .on_key_down(cx.listener(Self::selection_key))
            .relative()
            .flex_1();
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
            let branches = selection_tree::branches(rows.iter().map(|row| row.depth));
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
                div().flex().gap_1().flex_shrink_0().items_center().child(
                    div()
                        .id("snippet.filter")
                        .min_w_0()
                        .flex_1()
                        .tooltip(|win, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(format!(
                                "{} · {}",
                                label("snippet.search"),
                                itinavis::shortcut("Alt+Y")
                            ))
                            .build(win, cx)
                        })
                        .child(
                            Input::new(&self.filter)
                                .id("snippet.search")
                                .small()
                                .cleanable(true)
                                .aria_label(label("snippet.search")),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_end()
                    .gap_1()
                    .child(
                        order
                            .button("snippet.order", menu::order_label(order), narrow)
                            .disabled(self.busy || self.path.is_none())
                            .dropdown_menu(move |menu, _, _| Self::order_menu(menu, &owner, order)),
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
            .child(self.selection_bar(&query, narrow, compact_selection, cx))
            .child(self.selection_summary(cx))
            .child(list)
            .when_some(
                self.selection()
                    .filter(|(key, command)| command.matches(&key.name, &query)),
                |panel, (key, _)| self.command_preview(panel, key, cx),
            )
    }
}
