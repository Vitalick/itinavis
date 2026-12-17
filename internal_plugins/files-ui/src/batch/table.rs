use super::*;
use gpui_kit::component::{scroll::ScrollableElement, tooltip::Tooltip};

const HEADINGS: [&str; 6] = [
    "batch.old",
    "columns.extension",
    "batch.new",
    "columns.size",
    "batch.mask.date",
    "properties.path",
];

// Virtual rows are measured independently of the heading. Share actual column
// boundaries so neither a long name nor scrolling can shift the metadata.
#[derive(Clone, Copy)]
struct Grid {
    widths: [Pixels; HEADINGS.len()],
    width: Pixels,
}

impl Grid {
    fn new(available: Pixels, rem: Pixels) -> Self {
        let mut widths = [10., 4.25, 10., 6.75, 10., 10.].map(|n| rem * n);
        let minimum = widths.iter().sum::<Pixels>();
        let width = available.max(minimum);
        let extra = width - minimum;
        let share = (extra * 0.35).floor();
        widths[0] += share;
        widths[2] += share;
        widths[5] += extra - share * 2.;
        Self { widths, width }
    }

    fn cell(self, col: usize, edge: Hsla) -> Div {
        div()
            .flex_none()
            .w(self.widths[col])
            .h_full()
            .flex()
            .items_center()
            .px_2()
            .overflow_hidden()
            .when(col > 0, |d| d.border_l_1().border_color(edge))
    }

    fn text(col: usize, text: String) -> Div {
        div()
            .w_full()
            .truncate()
            .when(col == 3, |d| d.text_right())
            .when(col == 5, |d| d.text_ellipsis_middle())
            .child(text)
    }
}

impl Batch {
    fn sort(&mut self, col: usize, cx: &mut Context<Self>) {
        if self.pending || self.busy || self.items.len() != self.preview.names.len() {
            return;
        }
        let descending = self.sorted == Some((col, false));
        let mut order: Vec<_> = (0..self.items.len()).collect();
        order.sort_by_cached_key(|&i| {
            let item = &self.items[i];
            let key = match col {
                0 => filename(item),
                1 => columns::listing_value(item, "extension", true).unwrap_or_default(),
                2 => self.preview.names[i].clone(),
                _ => String::new(),
            };
            (
                if col == 3 { item.size } else { None },
                if col == 4 {
                    item.metadata.modified
                } else {
                    None
                },
                key.to_lowercase(),
                filename(item),
            )
        });
        if descending {
            order.reverse();
        }
        self.items = Arc::new(order.iter().map(|&i| self.items[i].clone()).collect());
        if let Some(names) = &mut self.manual {
            *names = order.iter().map(|&i| names[i].clone()).collect();
        }
        self.sorted = Some((col, descending));
        self.recalculate(cx);
    }

    pub(super) fn table(&self, size: Size<Pixels>, win: &Window, cx: &Context<Self>) -> Div {
        let grid = Grid::new(size.width, win.rem_size());
        let theme = cx.theme();
        let edge = theme.table_row_border;
        let hover = theme.list_hover;
        let head = FileDesign::Classic
            .column_header(cx)
            .id("batch-head")
            .test_support()
            .w(grid.width)
            .children(HEADINGS.into_iter().enumerate().map(|(i, key)| {
                let arrow = match self.sorted {
                    Some((c, true)) if c == i => " ↓",
                    Some((c, false)) if c == i => " ↑",
                    _ => "",
                };
                grid.cell(i, edge)
                    .id(("batch-col", i))
                    .test_support()
                    .role(Role::ColumnHeader)
                    .aria_label(label(key))
                    .child(Grid::text(i, format!("{}{arrow}", label(key))))
                    .when(i != 5, |d| {
                        d.cursor_pointer()
                            .on_click(cx.listener(move |s, _, _, cx| s.sort(i, cx)))
                    })
                    .map(|cell| {
                        itinavis_ui_components::motion::hover_fill(cell, (i != 5).then_some(hover))
                    })
            }));
        let list = uniform_list(
            "batch-table",
            self.items.len(),
            cx.processor(move |s, range: Range<usize>, _, cx| {
                let theme = cx.theme();
                let stripe = theme
                    .table_head
                    .opacity(if theme.is_dark() { 0.48 } else { 0.72 });
                let hover = theme.table_hover;
                range
                    .map(|i| {
                        let item = &s.items[i];
                        let old = filename(item);
                        let error = s.preview.errors.get(i).copied().flatten();
                        let new = s.preview.names.get(i).cloned().unwrap_or_default();
                        let changed = !new.is_empty() && old != new;
                        let tip = match error {
                            Some(key) => format!("{} · {old} → {new}", label(key)),
                            None => format!("{old} → {new}"),
                        };
                        let value =
                            |id| columns::listing_value(item, id, false).unwrap_or_default();
                        let cell = |col| {
                            grid.cell(col, edge.opacity(0.40))
                                .id(("batch-cell", i * HEADINGS.len() + col))
                                .test_support()
                        };
                        div()
                            .flex()
                            .items_center()
                            .w(grid.width)
                            .h_7()
                            .id(("batch-row", i))
                            .test_support()
                            .border_b_1()
                            .border_color(edge.opacity(0.34))
                            .when(i % 2 == 1, |d| d.bg(stripe))
                            .when(error.is_some(), |d| d.bg(theme.danger.opacity(0.10)))
                            .child(cell(0).child(Grid::text(0, old)))
                            .child(cell(1).child(Grid::text(1, value("extension"))))
                            .child(
                                cell(2)
                                    .when(changed && error.is_none(), |d| {
                                        d.font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.list_highlight_foreground)
                                            .bg(theme.list_active.opacity(0.50))
                                    })
                                    .when(error.is_some(), |d| d.text_color(theme.danger))
                                    .child(Grid::text(2, error.map(label).unwrap_or(new))),
                            )
                            .child(cell(3).child(Grid::text(3, value("size"))))
                            .child(cell(4).child(Grid::text(4, value("modified"))))
                            .child(
                                cell(5).text_color(theme.muted_foreground).child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_ellipsis_middle()
                                        .child(s.display_path.clone()),
                                ),
                            )
                            .tooltip(move |win, cx| Tooltip::new(tip.clone()).build(win, cx))
                            .map(|row| itinavis_ui_components::motion::hover_fill(row, Some(hover)))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();

        // The entire table scrolls horizontally. Keep both scrollbars inside
        // the pane, even when the path is outside the visible area.
        div()
            .size_full()
            .relative()
            .bg(theme.table.opacity(0.72))
            .child(
                div()
                    .id("batch-columns")
                    .test_support()
                    .size_full()
                    .track_scroll(&self.horizontal)
                    .overflow_x_scroll()
                    .child(
                        div()
                            .w(grid.width)
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(head)
                            .child(div().flex_1().min_h_0().child(list)),
                    ),
            )
            .vertical_scrollbar(&self.scroll)
            .when(grid.width > size.width, |d| {
                d.horizontal_scrollbar(&self.horizontal)
            })
    }
}
