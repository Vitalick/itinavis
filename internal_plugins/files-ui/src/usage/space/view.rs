use super::*;
use gpui_kit::component::{progress::Progress, scroll::ScrollableElement};

impl TileHost for SpaceAnalysis {
    fn map(&self) -> Option<&SizeMap> {
        self.map.as_ref()
    }

    fn map_mut(&mut self) -> Option<&mut SizeMap> {
        self.map.as_mut()
    }

    fn show_result(&mut self, id: usize, cx: &mut Context<Self>) -> bool {
        let Some(map) = &mut self.map else {
            return false;
        };
        let Some(parent) = map.report.nodes[id].parent else {
            return false;
        };
        let Some(row) = map.report.nodes[parent]
            .children
            .iter()
            .position(|&i| i == id)
        else {
            return false;
        };
        // Locate the match inside the immutable report. The live tab only
        // changes after a separate, validated "Show in folder" action.
        map.zoom.clear();
        map.zoom_in(Target::Entry(parent));
        self.select_row(row);
        cx.notify();
        true
    }

    fn tile_hint(&self, tile: Tile) -> String {
        self.map.as_ref().map_or_else(String::new, |map| {
            map.tooltip(tile, |p| self.display(&self.path.join(p)))
        })
    }

    fn click_tile(
        &mut self,
        target: Target,
        double: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(win, cx);
        let Some(map) = self.map.as_mut() else { return };
        map.opening = None;
        let region = map.viewport();
        if let Some(index) = Self::children(map).iter().position(|&i| i == target.id()) {
            self.select_row(index);
        } else if let Target::Entry(mut id) = target {
            // A nested tile has no row yet. Select its containing row while the
            // details below the list point to the exact nested item.
            while let Some(parent) = map.report.nodes[id].parent {
                if parent == region.folder {
                    if let Some(index) = Self::children(map).iter().position(|&i| i == id) {
                        self.select_row(index);
                    }
                    break;
                }
                id = parent;
            }
        }
        self.selected = Some(target);
        if double {
            self.zoom();
        }
        cx.notify();
    }
}

impl SpaceAnalysis {
    fn display(&self, path: &Path) -> SharedString {
        if let Some(source) = self.source.upgrade() {
            return display_path(source.as_ref(), path);
        }
        let path = path.to_string_lossy();
        if self.remote {
            path.replace('\\', "/").into()
        } else {
            path.into_owned().into()
        }
    }

    fn children(map: &SizeMap) -> &[usize] {
        let region = map.viewport();
        &map.report.nodes[region.folder].children[region.start..]
    }

    pub(super) fn select_row(&mut self, row: usize) {
        let Some(map) = &mut self.map else { return };
        map.opening = None;
        let children = Self::children(map);
        self.row = row.min(children.len().saturating_sub(1));
        self.selected = children.get(self.row).copied().map(Target::Entry);
        self.scroll
            .scroll_to_item(self.row, ScrollStrategy::Nearest);
    }

    fn zoom(&mut self) {
        let (Some(map), Some(target)) = (&mut self.map, self.selected) else {
            return;
        };
        if let Some(region) = map.zoom_target(target) {
            map.zoom.push(region);
            self.select_row(0);
        }
    }

    fn back(&mut self) {
        let Some(map) = &mut self.map else { return };
        if let Some(previous) = map.zoom.pop() {
            let index = Self::children(map)
                .iter()
                .position(|&id| id == previous.folder)
                .unwrap_or_default();
            self.select_row(index);
        }
    }

    fn jump_to(&mut self, folder: usize) {
        let Some(map) = self.map.as_mut() else { return };
        let previous = map.viewport().folder;
        if folder != map.root
            && !map
                .report
                .nodes
                .get(folder)
                .is_some_and(|node| node.kind == Kind::Folder)
        {
            return;
        }
        map.zoom.clear();
        if folder != map.root {
            map.zoom.push(map.region(folder));
        }
        let index = Self::children(map)
            .iter()
            .position(|&id| id == previous)
            .unwrap_or_default();
        self.select_row(index);
    }

    fn ancestors(&self, map: &SizeMap, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mut current = map.viewport().folder;
        let mut parents = Vec::new();
        while current != map.root {
            let Some(parent) = map.report.nodes[current].parent else {
                break;
            };
            current = parent;
            let title = if current == map.root {
                self.title.to_string()
            } else {
                map.report.nodes[current]
                    .name
                    .to_string_lossy()
                    .into_owned()
            };
            parents.push((current, title));
        }
        let owner = cx.weak_entity();
        let report = Arc::downgrade(&map.report);
        Button::new("space-parents")
            .small()
            .ghost()
            .icon(assets::IconName::ChevronDown)
            .accessibility_label(label("folder_tree"))
            .tooltip(label("folder_tree"))
            .disabled(parents.is_empty())
            .dropdown_menu(move |mut menu, _, _| {
                for (id, name) in parents.iter().rev() {
                    let owner = owner.clone();
                    let report = report.clone();
                    let id = *id;
                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                        move |_, win, cx| {
                            let _ =
                                owner.update(cx, |view, cx| {
                                    if view.map.as_ref().is_some_and(|map| {
                                        report.as_ptr() == Arc::as_ptr(&map.report)
                                    }) {
                                        view.jump_to(id);
                                        view.focus.focus(win, cx);
                                        cx.notify();
                                    }
                                });
                        },
                    ));
                }
                menu.scrollable(true)
            })
    }

    fn key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(win)
            || event.keystroke.modifiers != Modifiers::default()
            || win.has_active_dialog(cx) && self.host.is_some()
        {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" if self.host.is_some() => {
                let _ = self.pane.update(cx, |_, cx| cx.emit(PaneEvent::Reveal));
            }
            _ if self.map.is_none() => return,
            "home" => self.select_row(0),
            "end" => self.select_row(usize::MAX),
            "up" => self.select_row(self.row.saturating_sub(1)),
            "down" => self.select_row(self.row + 1),
            "enter" | "right" => self.zoom(),
            "left" | "backspace" => self.back(),
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn reveal(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(Target::Entry(id)) = self.selected else {
            return;
        };
        let Some(owner) = self.pane.upgrade().filter(|p| self.same_source(p.read(cx))) else {
            self.error = Some(label("space_source_closed"));
            cx.notify();
            return;
        };
        let pane = owner.read(cx);
        if !pane.ready() {
            self.error = Some(label("map_changed"));
            cx.notify();
            return;
        }
        let root = pane.folder.at(self.path.clone());
        let before = pane.folder.path.clone();
        let mask = pane.mask.clone();
        let options = pane.options;
        let Some(map) = &mut self.map else { return };
        let relative = map.report.path_below(map.root, id);
        let kind = map.report.nodes[id].kind;
        self.error = None;
        self.focus.focus(win, cx);
        map.opening = Some(cx.spawn_in(win, async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    open::resolve(&root, &relative, kind, false, options, &mask)
                })
                .await;
            let _ = view.update_in(cx, |view, win, cx| {
                let Some(map) = &mut view.map else { return };
                map.opening = None;
                cx.notify();
                // A backgrounded window must not close some other dialog.
                if !view.focus.is_focused(win) {
                    return;
                }
                let (visit, entries) = match result {
                    Ok(found) => found,
                    Err(error) => {
                        view.error = Some(error.to_string());
                        return;
                    }
                };
                let job = cx.entity_id();
                let result = view.pane.update(cx, |pane, cx| {
                    if view.host.is_none() && !pane.activities.showing(job) {
                        return Err("map_changed");
                    }
                    if !view.same_source(pane) || !pane.ready() || pane.folder.path != before {
                        return Err("map_changed");
                    }
                    let ix = (visit.path == pane.folder.path).then_some(pane.history_ix);
                    if pane.path_locked && ix.is_none() {
                        return Err("tab_path_locked");
                    }
                    pane.accept_listing(visit, ix, entries, cx);
                    cx.emit(PaneEvent::Reveal);
                    cx.notify();
                    Ok(pane.activities.clone())
                });
                match result.unwrap_or(Err("space_source_closed")) {
                    Ok(jobs) => jobs.reveal_origin(win, cx),
                    Err(key) => view.error = Some(label(key)),
                }
            });
        }));
        cx.notify();
    }

    fn row_element(&self, i: usize, cx: &Context<Self>) -> AnyElement {
        let Some(map) = &self.map else {
            return div().into_any_element();
        };
        let id = Self::children(map)[i];
        let node = &map.report.nodes[id];
        let name = node.name.to_string_lossy().into_owned();
        let percent = node.bytes as f64 / map.viewport().bytes.max(1) as f64 * 100.;
        let size = format_size(node.bytes, self.exact);
        let selected = self.row == i && matches!(self.selected, Some(Target::Entry(_)));
        let share = format!("{}%", decimal(percent));
        let icon = if node.kind == Kind::Folder {
            IconName::Folder
        } else {
            IconName::File
        };
        div()
            .id(("space-row", i))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_selected(selected)
            .aria_label(format!("{name} · {size} · {share}"))
            .w_full()
            .h_7()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .when(selected, |d| d.bg(cx.theme().list_active))
            .when(!selected, |d| d.hover(|d| d.bg(cx.theme().list_hover)))
            .child(Icon::new(icon).small())
            .child(div().min_w_0().flex_1().truncate().child(name))
            .when(!node.complete, |d| {
                d.child(Icon::new(assets::IconName::TriangleAlert).small())
            })
            .child(
                div().w(relative(0.32)).flex_shrink_0().child(
                    Progress::new(("space-percent", i))
                        .xsmall()
                        .accessibility_label(label("map_parent"))
                        .value(percent as f32),
                ),
            )
            .child(
                div()
                    .w(rems(3.5))
                    .flex_shrink_0()
                    .text_right()
                    .text_xs()
                    .child(share),
            )
            .child(
                div()
                    .w_24()
                    .flex_shrink_0()
                    .text_right()
                    .truncate()
                    .child(size),
            )
            .on_click(cx.listener(move |view, event: &ClickEvent, win, cx| {
                view.focus.focus(win, cx);
                view.select_row(i);
                if event.click_count() == 2 {
                    view.zoom();
                }
                cx.notify();
            }))
            .into_any_element()
    }

    fn results(&self, map: &SizeMap, wide: bool, cx: &Context<Self>) -> Div {
        let region = map.viewport();
        let parent = self.display(
            &self
                .path
                .join(map.report.path_below(map.root, region.folder)),
        );
        let selected = self.selected.and_then(|t| match t {
            Target::Entry(id) => Some(id),
            _ => None,
        });
        let path = match self.selected {
            Some(Target::Entry(id)) => {
                let node = &map.report.nodes[id];
                let path = self.display(&self.path.join(map.report.path_below(map.root, id)));
                let total = map.report.nodes[map.root].bytes.max(1);
                let share = decimal(node.bytes as f64 / total as f64 * 100.);
                let mut detail = format!(
                    "{path} · {} · {} {share}%",
                    format_size(node.bytes, true),
                    label("space_all")
                );
                if node.kind == Kind::Folder {
                    let (files, folders) = self.counts.get(&id).copied().unwrap_or_default();
                    let _ = write!(
                        detail,
                        " · {} {files} · {} {folders}",
                        label("space_files"),
                        label("space_folders")
                    );
                }
                detail
            }
            Some(Target::Others(_)) => label("map_other"),
            Some(Target::Unknown(_)) => label("map_unknown"),
            None => label("space_empty"),
        };
        let toolbar = div()
            .flex()
            .items_center()
            .gap_1()
            .when(!map.zoom.is_empty(), |d| {
                d.child(
                    Button::new("space-root")
                        .small()
                        .ghost()
                        .icon(assets::IconName::Folder)
                        .accessibility_label(label("space_root"))
                        .tooltip(label("space_root"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            if let Some(map) = &view.map {
                                view.jump_to(map.root);
                                cx.notify();
                            }
                        })),
                )
            })
            .child(
                Button::new("space-back")
                    .small()
                    .ghost()
                    .icon(assets::IconName::ArrowLeft)
                    .accessibility_label(label("map_back"))
                    .tooltip(label("map_back"))
                    .disabled(map.zoom.is_empty())
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.back();
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_ellipsis_middle()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(parent),
            )
            .when(!map.zoom.is_empty(), |d| d.child(self.ancestors(map, cx)))
            .child(format_size(region.bytes, self.exact))
            .child(SizeMap::search_button(cx))
            .child(map.depth_button(cx))
            .child(
                Button::new("space-zoom")
                    .small()
                    .ghost()
                    .icon(assets::IconName::ZoomIn)
                    .accessibility_label(label("map_zoom"))
                    .tooltip(label("map_zoom"))
                    .disabled(self.selected.and_then(|t| map.zoom_target(t)).is_none())
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.zoom();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("space-reveal")
                    .small()
                    .ghost()
                    .icon(assets::IconName::FolderSearch)
                    .accessibility_label(label("map_reveal"))
                    .tooltip(label("map_reveal"))
                    .loading(map.opening.is_some())
                    .disabled(selected.is_none() || self.pane.upgrade().is_none())
                    .on_click(cx.listener(|view, _, win, cx| view.reveal(win, cx))),
            );
        let rows = uniform_list(
            "space-files",
            Self::children(map).len(),
            cx.processor(|view, range: Range<usize>, _, cx| {
                range.map(|i| view.row_element(i, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let chart = div()
            .id("space-map")
            .test_support()
            .role(Role::ListBox)
            .aria_label(label("size_map"))
            .min_h_0()
            .min_w_0()
            .flex_1()
            .relative()
            .overflow_hidden()
            .child(container_query(cx.processor(
                |view, size: Size<Pixels>, win, cx| {
                    let rem = win.rem_size();
                    view.map.as_ref().map_or_else(div, |map| {
                        map.render_tiles(
                            view.selected,
                            view.exact,
                            size.width / rem,
                            size.height / rem,
                            cx,
                        )
                    })
                },
            )));
        let list = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_7()
                    .gap_2()
                    .px_2()
                    .text_xs()
                    .bg(cx.theme().list_head)
                    .child(div().min_w_0().flex_1().truncate().child(label("name")))
                    .child(div().w(rems(3.5)).text_right().child(label("space_share")))
                    .child(div().w_24().text_right().child(label("size"))),
            )
            .child(
                div()
                    .id("space-list")
                    .test_support()
                    .role(Role::ListBox)
                    .aria_label(label("files"))
                    .relative()
                    .min_h_0()
                    .flex_1()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(rows)
                    .vertical_scrollbar(&self.scroll),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .gap_1()
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .when(!wide, |d| d.flex_col())
                    .min_h_0()
                    .min_w_0()
                    .flex_1()
                    .gap_2()
                    .child(list)
                    .child(chart),
            )
            .child(
                div()
                    .id("space-inspector")
                    .test_support()
                    .px_2()
                    .py_1()
                    .bg(cx.theme().list_head)
                    .text_xs()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis_middle()
                    .child(path.clone())
                    .tooltip(move |win, cx| Tooltip::new(path.clone()).build(win, cx)),
            )
    }

    fn details(&self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(map) = &self.map {
            let depth = map.report.relative_path(map.root).components().count();
            let base = self.path.ancestors().nth(depth).unwrap_or(&self.path);
            FilePane::show_issues(&map.report, base, |p| self.display(p), win, cx);
        }
    }
}

impl Render for SpaceAnalysis {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.progress();
        let running = self.pending.is_some();
        let height = (win.viewport_size().height - px(140.)).max(px(150.));
        let height = if self.expanded {
            height
        } else {
            height.min(px(525.))
        };
        let elapsed = if running {
            self.started.elapsed()
        } else {
            self.elapsed
        };
        let mut stats = format!(
            "{} · {} {} · {} {}",
            format_size(p.bytes, self.exact),
            label("space_files"),
            p.files,
            label("space_folders"),
            p.folders.saturating_sub(1)
        );
        if running || !elapsed.is_zero() {
            let _ = write!(
                stats,
                " · {} {} {}",
                label("folder_elapsed"),
                elapsed.as_secs(),
                label("folder_seconds")
            );
        }
        let button = if running {
            "folder_stop"
        } else {
            "folder_recalculate"
        };
        div()
            .id("space-analysis")
            .test_support()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .capture_key_down(cx.listener(Self::key))
            .text_sm()
            .when(self.in_tab, |d| d.size_full())
            .when(!self.in_tab, |d| d.h(height))
            .min_w_0()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(self.host.is_some(), |row| {
                        row.child(
                            Button::new("job-hide")
                                .small()
                                .ghost()
                                .icon(assets::IconName::ArrowLeft)
                                .accessibility_label(label("space_origin"))
                                .tooltip(label("space_origin"))
                                .disabled(self.pane.upgrade().is_none())
                                .on_click(cx.listener(|view, _, _, cx| {
                                    let _ =
                                        view.pane.update(cx, |_, cx| cx.emit(PaneEvent::Reveal));
                                })),
                        )
                    })
                    .child(
                        div()
                            .id("space-summary")
                            .role(Role::Status)
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(stats.clone())
                            .tooltip(move |win, cx| Tooltip::new(stats.clone()).build(win, cx)),
                    )
                    .when(p.skipped > 0, |d| {
                        d.child(
                            Button::new("space-errors")
                                .small()
                                .ghost()
                                .icon(assets::IconName::TriangleAlert)
                                .label(format!("{} {}", label("scan_skipped"), p.skipped))
                                .disabled(self.map.is_none())
                                .on_click(cx.listener(|view, _, win, cx| view.details(win, cx))),
                        )
                    })
                    .child(
                        Button::new("space-run")
                            .small()
                            .label(label(button))
                            .disabled(!running && self.pane.upgrade().is_none())
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if running {
                                    view.stop(cx);
                                } else {
                                    view.restart(cx);
                                }
                            })),
                    )
                    .when_some(self.host.clone(), |row, host| {
                        let close = host.clone();
                        let title = label(if self.expanded {
                            "job_restore"
                        } else {
                            "job_expand"
                        });
                        row.child(
                            Button::new("job-expand")
                                .small()
                                .ghost()
                                .icon(if self.expanded {
                                    IconName::WindowRestore
                                } else {
                                    IconName::WindowMaximize
                                })
                                .accessibility_label(title.clone())
                                .tooltip(title)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.expanded = !view.expanded;
                                    let _ =
                                        host.update(cx, |_, cx| cx.emit(PaneEvent::ExpandAnalysis));
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("job-close")
                                .small()
                                .ghost()
                                .icon(IconName::Close)
                                .accessibility_label(label("job_close"))
                                .tooltip(label("job_close"))
                                .on_click(move |_, _, cx| {
                                    let _ =
                                        close.update(cx, |_, cx| cx.emit(PaneEvent::CloseAnalysis));
                                }),
                        )
                    }),
            )
            .when_some(self.error.clone(), |d, message| {
                d.child(div().text_color(cx.theme().danger).child(message))
            })
            .when(running, |d| {
                d.child(
                    Progress::new("space-running")
                        .small()
                        .loading(true)
                        .accessibility_label(label("folder_running")),
                )
            })
            .when(self.map.is_none(), |d| {
                d.child(div().text_xs().truncate().child(self.title.clone()))
            })
            .when(self.status() == Status::Stopped, |d| {
                d.child(label("cancelled"))
            })
            .when(self.map.is_some(), |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .child(container_query(cx.processor(
                            |view, size: Size<Pixels>, win, cx| {
                                view.map.as_ref().map_or_else(div, |map| {
                                    view.results(
                                        map,
                                        view.in_tab && size.width >= win.rem_size() * 63.,
                                        cx,
                                    )
                                })
                            },
                        ))),
                )
            })
    }
}
