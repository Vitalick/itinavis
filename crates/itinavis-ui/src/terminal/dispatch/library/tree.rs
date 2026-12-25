use super::*;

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
        let Some(key) = &self.selected else { return };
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
                let selected = self.selected.as_ref() == Some(&key);
                Button::new(SharedString::from(format!("{source}-command-{name}")))
                    .selected(selected)
                    .toggled(selected)
                    .child(sidebar_tree::leaf(true, cx))
                    .child(div().flex_1().min_w_0().truncate().child(caption))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |s, _, win, cx| s.choose(key.clone(), win, cx)))
            }
        };
        div()
            .relative()
            .pl(branch.indent())
            .child(branch.guides(cx))
            .child(
                button
                    .small()
                    .ghost()
                    .w_full()
                    .px_0()
                    .tooltip(row.key.caption(name))
                    .accessibility_label(row.key.caption(name)),
            )
    }

    pub(super) fn command_list(&self, cx: &Context<Self>) -> Div {
        let query = self.query(cx);
        let rows = self.command_rows(&query);
        let list = div()
            .id("library-content")
            .test_support()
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
        let actions = itinavis_ui_components::ButtonGroup::new("snippet-actions")
            .xsmall()
            .compact()
            .disabled(self.busy)
            .child(
                Button::new("snippet.new")
                    .icon(crate::assets::IconName::Plus)
                    .label(label("snippet.new"))
                    .on_click(
                        cx.listener(|s, _, win, cx| s.edit_command(CommandEditor::New, win, cx)),
                    ),
            )
            .child(
                Button::new("snippet.import")
                    .icon(crate::assets::IconName::FileInput)
                    .label(label("snippet.import"))
                    .on_click(cx.listener(Self::import)),
            );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_1()
            .child(
                Input::new(&self.filter)
                    .id("snippet.search")
                    .small()
                    .cleanable(true)
                    .aria_label(label("snippet.search")),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap_1()
                    .items_center()
                    .justify_between()
                    .child(actions)
                    .child(
                        Button::new("snippet-refresh")
                            .xsmall()
                            .ghost()
                            .icon(crate::assets::IconName::RefreshCw)
                            .accessibility_label(label("common.refresh"))
                            .tooltip(label("common.refresh"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.busy = true;
                                Self::reload(cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(list)
            .when_some(
                self.selection()
                    .filter(|(key, command)| command.matches(&key.name, &query)),
                |panel, (key, command)| self.command_preview(panel, key, command, cx),
            )
    }
}
