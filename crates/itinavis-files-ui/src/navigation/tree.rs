use super::*;

// Only expanded branches have rows. Closing a branch drops all descendant requests.
#[derive(Default)]
pub(crate) struct FolderTree {
    rows: Vec<Node>,
    scroll: UniformListScrollHandle,
}

struct Node {
    path: Arc<Path>,
    depth: usize,
    state: Branch,
}

enum Branch {
    Closed,
    Loading { _task: Task<()> },
    Open,
    Empty,
}

fn folders<'a>(entries: impl Iterator<Item = &'a Entry>, dots: bool) -> Vec<Arc<Path>> {
    let mut paths: Vec<_> = entries
        .filter(|e| e.kind == Kind::Folder && filter::visible(&e.path, "", dots))
        .map(|e| Arc::<Path>::from(e.path.as_path()))
        .collect();
    paths.sort_by_cached_key(|p| name(p).to_lowercase());
    paths
}

impl FolderTree {
    fn collapse(&mut self, ix: usize) {
        let depth = self.rows[ix].depth;
        let count = self.rows[ix + 1..]
            .iter()
            .take_while(|row| row.depth > depth)
            .count();
        self.rows.drain(ix + 1..ix + 1 + count);
        self.rows[ix].state = Branch::Closed;
    }

    fn expand(&mut self, ix: usize, paths: Vec<Arc<Path>>) {
        self.collapse(ix);
        self.rows[ix].state = if paths.is_empty() {
            Branch::Empty
        } else {
            Branch::Open
        };
        let depth = self.rows[ix].depth + 1;
        self.rows.splice(
            ix + 1..ix + 1,
            paths.into_iter().map(|path| Node {
                path,
                depth,
                state: Branch::Closed,
            }),
        );
    }

    pub(super) fn render(&self, cx: &Context<FilePane>) -> impl IntoElement + use<> {
        div()
            .id("folders")
            .role(Role::Tree)
            .aria_label(label("folder_tree"))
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
                .map(|(depth, path)| Node {
                    path: Arc::from(path),
                    depth,
                    state: Branch::Open,
                })
                .collect();
            tree.rows.len() - 1
        };
        tree.expand(
            ix,
            folders(
                self.entries.iter().chain(&self.hidden),
                self.options.show_dotfiles,
            ),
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
                let dots = self.options.show_dotfiles;
                let folder = path.clone();
                let job = cx.background_spawn(async move {
                    source
                        .list(&folder)
                        .map(|entries| folders(entries.iter(), dots))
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
                tree.rows[ix].state = Branch::Loading { _task: task };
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
                let selected = *path == self.folder.path;
                let expanded = matches!(row.state, Branch::Open);
                let hover = cx.theme().list_hover;
                let action = label(if expanded {
                    "collapse_folder"
                } else {
                    "expand_folder"
                });
                let item = name(&path);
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
                    div()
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
                        .when(selected, |d| d.bg(cx.theme().list_active))
                        .when(!selected, |d| d.hover(move |s| s.bg(hover)))
                        .child(
                            div()
                                .w_5()
                                .flex_shrink_0()
                                .when(!matches!(row.state, Branch::Empty), |d| d.child(disclosure)),
                        )
                        .child(
                            Icon::new(IconName::Folder)
                                .small()
                                .text_color(cx.theme().link),
                        )
                        .child(div().min_w_0().truncate().child(item))
                        .on_click(cx.listener(move |pane, _, _, cx| {
                            let Side::Tree(tree) = &pane.side else { return };
                            if tree.rows.get(ix).is_none_or(|row| row.path != path) {
                                return;
                            }
                            cx.emit(PaneEvent::Activate);
                            if *path != pane.folder.path {
                                pane.go_to(path.to_path_buf(), cx);
                            }
                        }))
                        .into_any_element(),
                )
            })
            .collect()
    }
}
