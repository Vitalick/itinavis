//! Render the flat grid with a pinned header and virtualized rows. The
//! horizontal scroller owns both, so columns remain aligned during scrolling.
use super::*;
use gpui_kit::component::tooltip::Tooltip;
use itinavis_viewer::document::{Column, Table, TableSort};

#[derive(Default)]
pub(super) struct TablePreview {
    pub(super) sort: Option<TableSort>,
    pub(super) scroll: UniformListScrollHandle,
    query: Option<SharedString>,
    indices: Vec<usize>,
}

fn width(column: &Column) -> f32 {
    2.25 + 0.62 * column.width as f32
}

fn next_sort(previous: Option<TableSort>, column: usize) -> Option<TableSort> {
    match previous {
        Some(sort) if sort.column == column && sort.descending => None,
        Some(sort) if sort.column == column => Some(TableSort {
            descending: true,
            ..sort
        }),
        _ => Some(TableSort {
            column,
            descending: false,
        }),
    }
}

fn one_line(value: &str) -> String {
    value
        .replace("\r\n", "↵")
        .chars()
        .map(|c| match c {
            '\n' | '\r' => '↵',
            '\t' => '⇥',
            c if c.is_control() => '�',
            c => c,
        })
        .collect()
}

impl TablePreview {
    pub(super) fn reload(&self) -> Self {
        Self {
            sort: self.sort,
            ..Default::default()
        }
    }

    pub(super) fn visible(&mut self, table: &Table, query: &SharedString) -> &[usize] {
        if self.query.as_ref() != Some(query) {
            self.indices = table.visible(query, self.sort);
            self.query = Some(query.clone());
        }
        &self.indices
    }

    pub(super) fn render_table_preview(
        &mut self,
        table: &Table,
        query: &SharedString,
        cx: &Context<PreviewPane>,
    ) -> AnyElement {
        let count = self.visible(table, query).len();
        let t = cx.theme();
        let header = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .bg(t.muted)
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .w(rems(4.))
                    .text_center()
                    .text_color(t.muted_foreground)
                    .child("#"),
            )
            .children(table.columns.iter().enumerate().map(|(i, column)| {
                let name = if column.title.is_empty() {
                    format!("#{}", i + 1)
                } else {
                    one_line(&column.title)
                };
                let active = self.sort.filter(|order| order.column == i);
                let heading = format!("{} · {name}", label("files.sort_by"));
                div()
                    .id(("preview-column", i))
                    .role(Role::Button)
                    .aria_label(heading.clone())
                    .h_7()
                    .w(rems(width(column)))
                    .px_2()
                    .gap_1()
                    .flex()
                    .items_center()
                    .border_l_1()
                    .border_color(t.border)
                    .map(|d| itinavis_ui_components::motion::hover_fill(d, Some(t.accent)))
                    .cursor_pointer()
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .when_some(active, |d, order| {
                        d.child(if order.descending { "↓" } else { "↑" })
                    })
                    .tooltip(move |win, cx| Tooltip::new(heading.clone()).build(win, cx))
                    .on_click(cx.listener(move |pane, _, _, cx| {
                        let table = &mut pane.text.table;
                        table.sort = next_sort(table.sort, i);
                        table.query = None;
                        table.scroll.scroll_to_item(0, ScrollStrategy::Top);
                        cx.notify();
                    }))
            }));
        let list = uniform_list(
            "preview-records",
            count,
            cx.processor(|pane, range: std::ops::Range<usize>, _, cx| {
                let Content::Ready {
                    document: Some(Ok(doc)),
                    ..
                } = &pane.content
                else {
                    return Vec::new();
                };
                let Some(table) = &doc.table else {
                    return Vec::new();
                };
                range
                    .filter_map(|index| {
                        let &i = pane.text.table.indices.get(index)?;
                        let line = doc.rows.get(i)?.line;
                        let values = table.cells.get(i)?;
                        let t = cx.theme();
                        let row = div()
                            .id(("preview-record", i))
                            .h_7()
                            .flex()
                            .items_center()
                            .when(index % 2 == 1, |s| s.bg(t.muted.opacity(0.35)))
                            .map(|d| itinavis_ui_components::motion::hover_fill(d, Some(t.muted)))
                            .when(pane.text.selected_row == Some(i), |s| s.bg(t.accent))
                            .on_click(cx.listener(move |pane, _, _, cx| pane.jump(i, cx)))
                            .child(
                                div()
                                    .w(rems(4.))
                                    .pr_2()
                                    .text_right()
                                    .text_xs()
                                    .text_color(t.muted_foreground)
                                    .child(line.to_string()),
                            )
                            .children(table.columns.iter().enumerate().map(|(column, schema)| {
                                let text = values.get(column).map_or("", String::as_str);
                                let full: SharedString = text.to_owned().into();
                                div()
                                    .id(("preview-cell", i * table.columns.len() + column))
                                    .w(rems(width(schema)))
                                    .px_2()
                                    .truncate()
                                    .font_family("monospace")
                                    .child(one_line(text))
                                    .when(!text.is_empty(), |d| {
                                        d.tooltip(move |win, cx| {
                                            Tooltip::new(full.clone()).build(win, cx)
                                        })
                                    })
                            }));
                        Some(row)
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        let total_width = 4. + table.columns.iter().map(width).sum::<f32>();
        div()
            .id("preview-table")
            .flex_1()
            .min_h_0()
            .overflow_x_scroll()
            .child(
                div()
                    .w(rems(total_width))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(header)
                    .when(count == 0, |d| {
                        d.child(div().p_2().text_color(t.muted_foreground).child(label(
                            if query.is_empty() {
                                "viewer.empty"
                            } else {
                                "editor.search.no_matches"
                            },
                        )))
                    })
                    .child(list),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{TableSort, next_sort, one_line};
    #[test]
    fn header_cycles_and_switching_columns_resets_direction() {
        let asc = next_sort(None, 1);
        let desc = next_sort(asc, 1);
        assert_eq!(
            desc,
            Some(TableSort {
                column: 1,
                descending: true
            })
        );
        assert_eq!(next_sort(desc, 1), None);
        assert_eq!(
            next_sort(desc, 0),
            Some(TableSort {
                column: 0,
                descending: false
            })
        );
        assert_eq!(one_line("a\r\nb\tc\u{1}"), "a↵b⇥c�");
    }
}
