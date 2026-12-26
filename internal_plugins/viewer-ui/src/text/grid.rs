//! Inline grids share the document's scroll owner. Keep one immediate child
//! per source row, including when a filter or page repeats a table header.
use super::*;
use gpui_kit::component::{
    ChildElement,
    link::Link,
    table::{TableCell, TableHead, TableRow},
    tooltip::Tooltip,
};
use itinavis_viewer::document::wire::grid::{self, Align, Cell, Grid};

/// Keep the usual 300-block page for prose and narrow tables. Bound the
/// number of live cells for wide reports, independent of filters or sorting.
pub(super) fn page_size(doc: &Document) -> usize {
    let columns = doc.grid_widths.values().map(Vec::len).max().unwrap_or(1);
    (grid::PAGE_CELLS / columns.max(1)).clamp(1, 300)
}

/// Short columns keep their labels. Prose wraps before it can consume the
/// viewport, and wide tables scroll as a unit with the rest of the document.
fn minimum(chars: usize) -> f32 {
    1.5 + chars.clamp(6, 24) as f32 * 0.5
}

fn cell_text(row: &Row, cell: &Cell, cx: &App) -> AnyElement {
    let text = &row.text[cell.range.clone()];
    let t = cx.theme();
    let mut links = Vec::new();
    let styled = StyledText::new(text.to_owned()).with_highlights(cell.marks.iter().map(|mark| {
        let range = mark.start - cell.range.start..mark.end - cell.range.start;
        let link = mark
            .link
            .checked_sub(1)
            .and_then(|i| row.links.get(usize::from(i)));
        if let Some((_, url)) = link {
            links.push((range.clone(), url.clone()));
        }
        let style = HighlightStyle {
            color: link.is_some().then_some(t.link),
            underline: link.is_some().then_some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            font_weight: (mark.flags & grid::BOLD != 0).then_some(FontWeight::BOLD),
            font_style: (mark.flags & grid::ITALIC != 0).then_some(FontStyle::Italic),
            strikethrough: (mark.flags & grid::STRIKE != 0).then_some(StrikethroughStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            background_color: (mark.flags & grid::CODE != 0).then_some(t.muted),
            ..Default::default()
        };
        (range, style)
    }));
    if links.is_empty() {
        return styled.into_any_element();
    }
    if let [(range, url)] = links.as_slice()
        && range == &(0..text.len())
    {
        return Link::new("table-link")
            .href(url.clone())
            .child(styled)
            .into_any_element();
    }
    let ranges = links.iter().map(|(range, _)| range.clone()).collect();
    let links = std::rc::Rc::new(links);
    let hints = links.clone();
    InteractiveText::new("table-links", styled)
        .tooltip(move |offset, win, cx| {
            let (_, url) = hints.iter().find(|(range, _)| range.contains(&offset))?;
            Some(Tooltip::new(url.clone()).build(win, cx))
        })
        .on_click(ranges, move |index, _, cx| {
            cx.stop_propagation();
            cx.open_url(&links[index].1);
        })
        .into_any_element()
}

impl PreviewPane {
    pub(super) fn render_document_item(
        &self,
        doc: &Document,
        page: &[usize],
        pos: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let index = page[pos];
        let row = &doc.rows[index];
        let Some(grid) = &row.grid else {
            return self.render_document_row(index, row, doc.outline.line_numbers, cx);
        };
        let widths = &doc.grid_widths[&grid.header];
        let first = pos == 0
            || doc.rows[page[pos - 1]]
                .grid
                .as_ref()
                .is_none_or(|prev| prev.header != grid.header);
        let last = page
            .get(pos + 1)
            .and_then(|next| doc.rows[*next].grid.as_ref())
            .is_none_or(|next| next.header != grid.header);
        let inset = row.depth.min(12) as f32 * 0.8;
        let width = widths.iter().copied().map(minimum).sum::<f32>();
        let mut block = div()
            .w_full()
            .min_w(rems(width + inset))
            .pl(rems(inset))
            .when(first, |d| d.pt_2())
            .when(last, |d| d.pb_2());
        if first && grid.header != index {
            let header = &doc.rows[grid.header];
            if let Some(head) = &header.grid {
                block = block.child(self.render_grid_row(grid.header, header, head, widths, cx));
            }
        }
        block
            .child(
                self.render_grid_row(index, row, grid, widths, cx)
                    .when(last, |d| d.border_b_1().rounded_b_md().overflow_hidden()),
            )
            .into_any_element()
    }

    fn render_grid_row(
        &self,
        index: usize,
        row: &Row,
        grid: &Grid,
        widths: &[usize],
        cx: &Context<Self>,
    ) -> itinavis_ui_components::motion::HoverFill<Stateful<Div>> {
        let t = cx.theme();
        let header = grid.header == index;
        let mut line = TableRow::new()
            .id(("grid-row", index))
            .with_ix(index - grid.header)
            .small()
            .items_stretch()
            .text_sm()
            .when(header, |d| {
                d.bg(t.table_head).font_weight(FontWeight::SEMIBOLD)
            })
            .when(!header && (index - grid.header).is_multiple_of(2), |d| {
                d.bg(t.muted.opacity(0.35))
            })
            .when(self.text.selected_row == Some(index), |d| {
                d.bg(t.accent).text_color(t.accent_foreground)
            });
        for (column, cell) in grid.cells.iter().enumerate() {
            let width = widths[column];
            let content = div()
                .min_w_0()
                .w_full()
                .whitespace_normal()
                .when(cell.align == Align::Center, |d| d.text_center())
                .when(cell.align == Align::Right, |d| d.text_right())
                .when(
                    cell.marks.len() == 1
                        && cell.marks[0].flags & grid::CODE != 0
                        && cell.marks[0].start == cell.range.start
                        && cell.marks[0].end == cell.range.end,
                    |d| d.font_family("monospace"),
                )
                .child(cell_text(row, cell, cx));
            line = if header {
                line.child(column_style(TableHead::new(), width, column, cx).child(content))
            } else {
                line.child(column_style(TableCell::new(), width, column, cx).child(content))
            };
        }
        div()
            .id(("rich-row", index))
            .w_full()
            .border_x_1()
            .border_color(t.table_row_border)
            .when(header, |d| d.border_t_1().rounded_t_md().overflow_hidden())
            .child(line)
            .on_click(cx.listener(move |pane, _, _, cx| pane.jump(index, cx)))
            .map(|d| itinavis_ui_components::motion::hover_fill(d, Some(t.table_hover)))
    }
}

fn column_style<T: Styled + FluentBuilder>(cell: T, width: usize, column: usize, cx: &App) -> T {
    cell.w(rems(minimum(width)))
        .min_w_0()
        .min_h_7()
        .flex_grow(width.clamp(6, 48) as f32)
        .px_2()
        .py_1()
        .when(column > 0, |d| {
            d.border_l_1().border_color(cx.theme().table_row_border)
        })
}

#[cfg(test)]
mod tests {
    use crate::{Mode, PreviewPane, text::draft};
    use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
    use itinavis_viewer::document::Kind;
    use std::{path::Path, sync::Arc};

    #[gpui_kit::test]
    async fn wide_table_repeats_its_header_and_keeps_columns_reachable_on_the_next_page(
        cx: &mut TestAppContext,
    ) {
        let (window, pane) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                gpui_kit::open_window(Default::default(), cx, |_, cx| {
                    cx.new(|_| PreviewPane::new(Arc::default()))
                })
            })
            .await
            .unwrap();
        let mut source = format!("{}|\n{}|\n", "| Field ".repeat(18), "| :-- ".repeat(18));
        source.push_str(&format!("{}|\n", "| text ".repeat(18)).repeat(201));
        cx.simulate_window_resize(window, size(px(500.), px(700.)));
        pane.update(cx, |pane, cx| {
            pane.content = draft(Path::new("table.md"), source.into(), Some(Kind::Markdown));
            pane.text.more = 200;
            cx.notify();
        });
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find(("grid-row", 0usize)).visible());
            assert!(win.find(("grid-row", 200usize)).visible());
            assert_eq!(win.find_all(("table-cell", 0usize)).len(), 2);
            let scroll = pane.read(cx).text.scroll.clone();
            assert!(scroll.max_offset().x > px(0.));
            scroll.set_offset(gpui_kit::point(-scroll.max_offset().x, px(0.)));
            win.render_frame(cx);
            let tail = win.find(("table-head", 17usize)).bounds();
            assert!(tail.right() <= scroll.bounds().right());
            assert!(tail.left() >= scroll.bounds().left());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn table_columns_stay_aligned_and_visible_after_filtering_and_resizing(
        cx: &mut TestAppContext,
    ) {
        let (window, pane) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                gpui_kit::open_window(Default::default(), cx, |_, cx| {
                    cx.new(|_| PreviewPane::new(Arc::default()))
                })
            })
            .await
            .unwrap();
        let source = "# Inventory\n\n| Id | Item | Count |\n| -- | :--: | --: |\n| 1 | **a\\|b** | 100 |\n| 2 | needle *here* with [web](https://example.org) | 2 |\n";
        pane.update(cx, |pane, cx| {
            pane.content = draft(Path::new("table.md"), source.into(), Some(Kind::Markdown));
            pane.text.mode = Mode::Both;
            cx.notify();
        });
        for width in [1100., 430.] {
            cx.simulate_window_resize(window, size(px(width), px(900.)));
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                for col in 0..3_usize {
                    let header = win.find(("table-head", col)).bounds();
                    let cells = win.find_all(("table-cell", col));
                    assert_eq!(cells.len(), 2);
                    assert!(header.size.width > px(0.));
                    for cell in cells {
                        assert_eq!(cell.bounds().left(), header.left());
                        assert_eq!(cell.bounds().right(), header.right());
                    }
                }
                win.click(("grid-row", 2usize), cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update(|cx| assert_eq!(pane.read(cx).text.selected_row, Some(2)));
        }
        cx.update_window(window, |_, win, cx| {
            let input = pane.read(cx).text.search.clone().unwrap();
            input.update(cx, |input, cx| input.set_value("needle", win, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find(("grid-row", 1usize)).visible());
            assert!(win.find_all(("grid-row", 2usize)).is_empty());
            assert!(win.find(("grid-row", 3usize)).visible());
            win.click(("grid-row", 3usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let state = &pane.read(cx).text;
            assert_eq!(state.selected_row, Some(3));
            assert_eq!(
                state
                    .editor
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .cursor_position()
                    .line,
                5
            );
        });
    }
}
