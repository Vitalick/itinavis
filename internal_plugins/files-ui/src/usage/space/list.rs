//! A single set of columns for the live scan and the interactive snapshot.
use super::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{progress::Progress, scroll::ScrollableElement, spinner::Spinner};
use itinavis_analysis::{RowStatus, Scan, ScanRow};

fn number(text: String) -> Div {
    div()
        .w_20()
        .flex_shrink_0()
        .text_right()
        .truncate()
        .child(text)
}

fn sorted_rows(sizes: &[u64]) -> Vec<usize> {
    let mut order: Vec<_> = (0..sizes.len()).collect();
    order.sort_unstable_by_key(|&i| (std::cmp::Reverse(sizes[i]), i));
    order
}

impl SpaceAnalysis {
    pub(super) fn sort_live(&mut self, cx: &App) {
        if self.hovered_row.is_none()
            && let Some(scan) = self.live_scan(cx)
        {
            self.order = sorted_rows(&scan.row_sizes());
        }
    }

    fn hover_row(&mut self, row: usize, over: bool, cx: &mut Context<Self>) {
        if over {
            self.hovered_row = Some(row);
            cx.notify();
        } else if self.hovered_row == Some(row) {
            self.hovered_row = None;
            // Another row can receive the pointer in the same mouse move.
            let owner = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |view, cx| {
                    view.sort_live(cx);
                    cx.notify();
                });
            });
        }
    }

    pub(super) fn live_scan(&self, cx: &App) -> Option<&Scan> {
        let pending = self.pending.as_ref()?;
        // A shared traversal of an ancestor/subfolder has different rows.
        (pending.run.read(cx).path == self.path).then_some(&pending.scan)
    }

    pub(super) fn file_list(&self, count: usize, width: f32, cx: &Context<Self>) -> Div {
        let counts = width >= 48. && self.map.is_some();
        let bars = width >= 24.;
        let live = self.map.is_none();
        let header = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h_7()
            .gap_2()
            .px_2()
            .text_xs()
            .bg(cx.theme().list_head)
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(label("columns.name")),
            )
            .when(counts, |d| {
                d.child(number(label("usage.analysis.files")))
                    .child(number(label("usage.analysis.folders")))
            })
            .when(bars, |d| {
                d.child(
                    div()
                        .w(relative(0.26))
                        .flex_shrink_0()
                        .truncate()
                        .child(label("usage.analysis.usage")),
                )
            })
            .child(
                div()
                    .w(rems(3.5))
                    .flex_shrink_0()
                    .text_right()
                    .child(label("usage.analysis.share")),
            )
            .child(
                div()
                    .w_24()
                    .flex_shrink_0()
                    .text_right()
                    .child(label("columns.size")),
            );
        let rows = uniform_list(
            "space-files",
            count,
            cx.processor(move |view, range: Range<usize>, _, cx| {
                range
                    .map(|i| view.row_element(i, counts, bars, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let list = div()
            .id("space-list")
            .test_support()
            .role(Role::ListBox)
            .aria_label(label("files.title"))
            .relative()
            .min_h_0()
            .flex_1()
            .when(count > 0, |d| {
                d.child(rows).vertical_scrollbar(&self.scroll)
            })
            .when(count == 0, |d| {
                d.flex()
                    .items_center()
                    .justify_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(label(if live {
                        "usage.folder.running"
                    } else {
                        "usage.analysis.empty"
                    }))
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(header)
            .child(list)
    }

    fn row_element(&self, i: usize, counts: bool, bars: bool, cx: &Context<Self>) -> AnyElement {
        let (row, total, id) = if let Some(map) = self.map.as_ref() {
            let Some(&id) = Self::children(map).get(i) else {
                return div().into_any_element();
            };
            let node = &map.report.nodes[id];
            (
                ScanRow {
                    name: node.name.clone(),
                    kind: node.kind,
                    bytes: node.bytes,
                    status: if node.complete {
                        RowStatus::Complete
                    } else {
                        RowStatus::Partial
                    },
                },
                map.viewport().bytes,
                Some(id),
            )
        } else {
            let Some(scan) = self.live_scan(cx) else {
                return div().into_any_element();
            };
            let index = self.order.get(i).copied().unwrap_or(i);
            let Some(row) = scan.row(index) else {
                return div().into_any_element();
            };
            (row, scan.progress().bytes, None)
        };
        let name = row.name.to_string_lossy().into_owned();
        let percent = row.bytes as f64 / total.max(1) as f64 * 100.;
        let pending = row.status == RowStatus::Pending;
        let size = if pending {
            String::new()
        } else {
            format_size(row.bytes, self.exact)
        };
        let selected =
            id.is_some() && self.row == i && matches!(self.selected, Some(Target::Entry(_)));
        let share = if pending {
            String::new()
        } else {
            format!("{}%", decimal(percent))
        };
        let folder = row.kind == Kind::Folder;
        let icon = if folder {
            IconName::Folder
        } else {
            IconName::File
        };
        let status = label(match row.status {
            RowStatus::Pending => "usage.analysis.waiting",
            RowStatus::Running => "usage.folder.running",
            RowStatus::Complete => "status.complete",
            RowStatus::Partial => "usage.folder.partial",
        });
        let metric = label(if id.is_none() {
            "usage.analysis.running_share"
        } else {
            "usage.map.parent"
        });
        let hint = if id.is_none() && !pending {
            format!("{name} · {status}\n{metric} · {share}")
        } else {
            format!("{name} · {status}")
        };
        let owner = cx.weak_entity();
        let snapshot = self.map.as_ref().map(|map| Arc::downgrade(&map.report));
        let marked = id.is_some_and(|id| self.marked_folders.contains(&id));
        div()
            .id(("space-row", i))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_selected(selected)
            .when(selected && folder, |row| row.track_focus(&self.cursor_menu))
            .aria_label(format!("{hint} · {size} · {metric} {share}"))
            .w_full()
            .h_7()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .when(selected || marked, |d| d.bg(cx.theme().list_active))
            .map(|d| {
                itinavis_ui_components::motion::hover_fill(
                    d,
                    (!selected && !marked).then_some(cx.theme().list_hover),
                )
            })
            .when_some(id, |d, id| {
                d.child(div().w_4().flex_shrink_0().when(folder, |d| {
                    d.child(
                        Checkbox::new(("space-check", id))
                            .small()
                            .checked(marked)
                            .accessibility_label(name.clone())
                            .disabled(self.pending.is_some())
                            .on_click(cx.listener(move |view, _, win, cx| {
                                cx.stop_propagation();
                                view.focus.focus(win, cx);
                                view.select_row(i);
                                view.toggle_folder(id, cx);
                            })),
                    )
                }))
            })
            .child(Icon::new(icon).small())
            .child(div().min_w_0().flex_1().truncate().child(name))
            .when(pending, |d| {
                d.child(Icon::new(assets::IconName::Clock).small())
            })
            .when(row.status == RowStatus::Running, |d| {
                d.child(Spinner::new().small())
            })
            .when(row.status == RowStatus::Partial, |d| {
                d.child(Icon::new(assets::IconName::TriangleAlert).small())
            })
            .when(counts, |d| {
                let values = id
                    .filter(|_| folder)
                    .map(|key| self.counts.get(&key).copied().unwrap_or_default());
                d.child(number(values.map(|v| v.0.to_string()).unwrap_or_default()))
                    .child(number(values.map(|v| v.1.to_string()).unwrap_or_default()))
            })
            .when(bars, |d| {
                d.child(
                    div().w(relative(0.26)).flex_shrink_0().child(
                        Progress::new(("space-percent", i))
                            .xsmall()
                            .accessibility_label(metric)
                            .value(percent as f32),
                    ),
                )
            })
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
            .tooltip(move |win, cx| Tooltip::new(hint.clone()).build(win, cx))
            .when_some(id, |d, id| {
                d.on_click(cx.listener(move |view, event: &ClickEvent, win, cx| {
                    if !view
                        .map
                        .as_ref()
                        .is_some_and(|map| Self::children(map).get(i) == Some(&id))
                    {
                        return;
                    }
                    view.focus.focus(win, cx);
                    view.select_row(i);
                    if event.modifiers().control || event.modifiers().platform {
                        view.toggle_folder(id, cx);
                    } else if event.click_count() == 2 {
                        view.zoom();
                    }
                    cx.notify();
                }))
            })
            .map(|row| {
                if id.is_none() {
                    div()
                        .id(("space-live", i))
                        .on_hover(
                            cx.listener(move |view, over: &bool, _, cx| {
                                view.hover_row(i, *over, cx)
                            }),
                        )
                        .child(row)
                        .into_any_element()
                } else if folder {
                    row.context_menu(move |menu, _, cx| {
                        let Some(owner) = owner.upgrade() else {
                            return menu;
                        };
                        let view = owner.read(cx);
                        let disabled = view.pending.is_some() || view.pane.upgrade().is_none();
                        let snapshot = snapshot.clone();
                        menu.item(
                            PopupMenuItem::new(label("usage.analysis.rescan"))
                                .disabled(disabled)
                                .on_click(move |_, win, cx| {
                                    owner.update(cx, |view, cx| {
                                        if let (Some(map), Some(old)) = (&view.map, &snapshot)
                                            && Arc::as_ptr(&map.report) == old.as_ptr()
                                        {
                                            view.focus.focus(win, cx);
                                            view.rescan_selected(id, cx);
                                        }
                                    });
                                }),
                        )
                    })
                    .into_any_element()
                } else {
                    row.into_any_element()
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::sorted_rows;
    #[test]
    fn live_sizes_descend_with_stable_ties() {
        assert_eq!(sorted_rows(&[1, 9, 0, 9]), [1, 3, 0, 2]);
        assert_eq!(sorted_rows(&[10, 9, 0, 9]), [0, 1, 3, 2]);
    }
}
