use super::*;

// Only expanded branches have rows. Closing a branch drops all descendant requests.
#[derive(Default)]
pub(crate) struct FolderTree {
    rows: Vec<Node>,
    scroll: UniformListScrollHandle,
}

struct Node {
    path: Arc<Path>,
    hidden: bool,
    system: bool,
    depth: usize,
    state: Branch,
}

enum Branch {
    Closed,
    Loading { _task: Task<()>, _lifetime: Arc<()> },
    Open,
    Empty,
}

fn folders<'a>(
    entries: impl Iterator<Item = &'a Entry>,
    options: PaneOptions,
) -> Vec<(Arc<Path>, bool, bool)> {
    let mut paths: Vec<_> = entries
        .filter(|e| e.kind == Kind::Folder && filter::visible(e, options))
        .map(|e| (Arc::<Path>::from(e.path.as_path()), e.hidden, e.system))
        .collect();
    paths.sort_by_cached_key(|(p, ..)| name(p).to_lowercase());
    paths
}

impl FolderTree {
    pub(super) fn cancel_listing(&mut self, path: &Path) {
        if let Some(node) = self.rows.iter_mut().find(|r| r.path.as_ref() == path)
            && matches!(node.state, Branch::Loading { .. })
        {
            node.state = Branch::Closed;
        }
    }

    fn collapse(&mut self, ix: usize) {
        let depth = self.rows[ix].depth;
        let count = self.rows[ix + 1..]
            .iter()
            .take_while(|row| row.depth > depth)
            .count();
        self.rows.drain(ix + 1..ix + 1 + count);
        self.rows[ix].state = Branch::Closed;
    }

    fn expand(&mut self, ix: usize, paths: Vec<(Arc<Path>, bool, bool)>) {
        self.collapse(ix);
        self.rows[ix].state = if paths.is_empty() {
            Branch::Empty
        } else {
            Branch::Open
        };
        let depth = self.rows[ix].depth + 1;
        self.rows.splice(
            ix + 1..ix + 1,
            paths.into_iter().map(|(path, hidden, system)| Node {
                path,
                hidden,
                system,
                depth,
                state: Branch::Closed,
            }),
        );
    }

    pub(super) fn render(&self, cx: &Context<FilePane>) -> impl IntoElement + use<> {
        div()
            .id("folders")
            .role(Role::Tree)
            .aria_label(label("files.folders.tree"))
            .w(rems(17.))
            .max_w(relative(0.38))
            .flex_shrink_0()
            .h_full()
            .relative()
            .overflow_hidden()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border)
            .child(
                uniform_list(
                    "folder-tree",
                    self.rows.len(),
                    cx.processor(FilePane::tree_rows),
                )
                .track_scroll(&self.scroll)
                .size_full(),
            )
            .vertical_scrollbar(&self.scroll)
    }
}

impl FilePane {
    pub(crate) fn reveal_tree(&mut self, reset: bool) {
        let Side::Tree(tree) = &mut self.side else {
            return;
        };
        let ix = if !reset
            && let Some(ix) = tree
                .rows
                .iter()
                .position(|row| *row.path == self.folder.path)
        {
            ix
        } else {
            let mut paths: Vec<_> = self.folder.path.ancestors().collect();
            paths.reverse();
            tree.rows = paths
                .into_iter()
                .enumerate()
                .map(|(depth, path)| {
                    let old = tree.rows.iter().find(|r| r.path.as_ref() == path);
                    Node {
                        system: old.is_some_and(|r| r.system),
                        hidden: old.map_or_else(
                            || {
                                !crate::appearance::listing::has_attributes(
                                    self.folder.source.is_remote(),
                                ) && path
                                    .file_name()
                                    .is_some_and(|s| s.as_encoded_bytes().starts_with(b"."))
                            },
                            |r| r.hidden,
                        ),
                        path: Arc::from(path),
                        depth,
                        state: Branch::Open,
                    }
                })
                .collect();
            tree.rows.len() - 1
        };
        tree.expand(
            ix,
            folders(self.entries.iter().chain(&self.hidden), self.options),
        );
        tree.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
    }

    fn toggle_branch(&mut self, path: Arc<Path>, cx: &mut Context<Self>) {
        let Side::Tree(tree) = &mut self.side else {
            return;
        };
        let Some(ix) = tree.rows.iter().position(|r| r.path == path) else {
            return;
        };
        match tree.rows[ix].state {
            Branch::Open | Branch::Loading { .. } => tree.collapse(ix),
            Branch::Empty => return,
            Branch::Closed if *path == self.folder.path => self.reveal_tree(false),
            Branch::Closed => {
                let source = self.folder.source.clone();
                let options = self.options;
                let folder = path.clone();
                let lifetime = Arc::new(());
                let check = listing_probe(&lifetime);
                let job = cx.background_spawn(async move {
                    source
                        .list_checked(&folder, &check)
                        .map(|entries| folders(entries.iter(), options))
                });
                self.error = None;
                let task = cx.spawn(async move |owner, cx| {
                    let result = job.await;
                    let _ = owner.update(cx, |pane, cx| {
                        let Side::Tree(tree) = &mut pane.side else {
                            return;
                        };
                        let Some(ix) = tree.rows.iter().position(|r| {
                            r.path == path && matches!(r.state, Branch::Loading { .. })
                        }) else {
                            return;
                        };
                        match result {
                            Ok(paths) => tree.expand(ix, paths),
                            Err(error) => {
                                tree.rows[ix].state = Branch::Closed;
                                pane.error = Some(format!("{} · {error}", pane.path_label(&path)));
                            }
                        }
                        cx.notify();
                    });
                });
                tree.rows[ix].state = Branch::Loading {
                    _task: task,
                    _lifetime: lifetime,
                };
            }
        }
        cx.notify();
    }

    fn tree_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Side::Tree(tree) = &self.side else {
            return Vec::new();
        };
        range
            .filter_map(|ix| {
                let row = tree.rows.get(ix)?;
                let path = row.path.clone();
                let selected = path.as_ref() == self.displayed_path();
                let expanded = matches!(row.state, Branch::Open);
                let hover = cx.theme().list_hover;
                let action = label(if expanded {
                    "files.folders.collapse"
                } else {
                    "files.folders.expand"
                });
                let item = self.entry_name(&path, true);
                let style = self.options.selection;
                let full_path = self.path_label(&path);
                let disclosure = {
                    let path = path.clone();
                    Button::new("expand")
                        .ghost()
                        .xsmall()
                        .icon(if expanded {
                            assets::IconName::ChevronDown
                        } else {
                            assets::IconName::ChevronRight
                        })
                        .loading(matches!(row.state, Branch::Loading { .. }))
                        .accessibility_label(format!("{action} · {item}"))
                        .tooltip(action)
                        .on_click(cx.listener(move |pane, _, _, cx| {
                            cx.stop_propagation();
                            pane.toggle_branch(path.clone(), cx);
                        }))
                };
                Some(
                    style
                        .row(div(), selected, false, self.active, cx)
                        .id(path.clone())
                        .test_support()
                        .role(Role::TreeItem)
                        .aria_label(item.clone())
                        .tooltip(move |win, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(full_path.clone())
                                .build(win, cx)
                        })
                        .aria_selected(selected)
                        .aria_level(row.depth + 1)
                        .when(!matches!(row.state, Branch::Empty), |d| {
                            d.aria_expanded(expanded)
                        })
                        .h_8()
                        .when(self.options.compact, |d| d.h_6())
                        .flex()
                        .items_center()
                        .gap_1()
                        .w_full()
                        .pr_2()
                        .pl(rems(0.25 + row.depth.min(6) as f32 * 0.75))
                        .map(|d| {
                            itinavis_ui_components::motion::hover_fill(
                                d,
                                (!selected).then_some(hover),
                            )
                        })
                        .child(
                            div()
                                .w_5()
                                .flex_shrink_0()
                                .when(!matches!(row.state, Branch::Empty), |d| d.child(disclosure)),
                        )
                        .child(self.folder_glyph(&row.path, row.hidden, row.system, cx))
                        .child(style.name(item, selected, false, row.hidden, cx))
                        .on_click(cx.listener(move |pane, _, _, cx| {
                            let Side::Tree(tree) = &pane.side else { return };
                            if tree.rows.get(ix).is_none_or(|row| row.path != path) {
                                return;
                            }
                            cx.emit(PaneEvent::Activate);
                            if path.as_ref() == pane.displayed_path() {
                                return;
                            }
                            if *path == pane.folder.path && !pane.history.is_empty() {
                                pane.interrupt_navigation(cx);
                            } else {
                                pane.go_to(path.to_path_buf(), cx);
                            }
                        }))
                        .into_any_element(),
                )
            })
            .collect()
    }
}
