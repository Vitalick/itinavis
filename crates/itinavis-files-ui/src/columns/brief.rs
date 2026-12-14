//! Brief listings run down each column. Measure only visible columns and a
//! small overscan area. A long name expands its own column, never its neighbors.
use super::*;
use gpui_kit::component::scroll::ScrollableElement;

#[derive(Default)]
pub(super) struct Layout {
    base: Pixels,
    edges: Vec<Pixels>,
}

impl Layout {
    pub(super) fn clear(&mut self) {
        self.edges.clear();
    }

    fn reset(&mut self, columns: usize, base: Pixels) {
        self.base = base;
        self.edges.clear();
        self.edges.extend((0..=columns).map(|i| base * i as f32));
    }

    fn column(&self, x: Pixels) -> usize {
        self.edges
            .partition_point(|&edge| edge <= x)
            .saturating_sub(1)
            .min(self.edges.len() - 2)
    }

    fn reveal(&self, column: usize, left: Pixels, width: Pixels) -> Pixels {
        // Keep the beginning of a name wider than the viewport in sight.
        self.edges[column].min(left.max(self.edges[column + 1] - width))
    }

    fn fit(&mut self, range: Range<usize>, mut measure: impl FnMut(usize) -> Pixels) {
        let end = range.end;
        let mut shift = px(0.);
        for column in range {
            let right = self.edges[column] + measure(column);
            shift = shift.max(right - self.edges[column + 1]);
            self.edges[column + 1] += shift;
        }
        if shift > px(0.) {
            for edge in &mut self.edges[end + 1..] {
                *edge += shift;
            }
        }
    }
}

impl FilePane {
    fn brief_measure(&self, range: Range<usize>, window: &Window, cx: &App) -> Pixels {
        let mut style = window.text_style();
        if let Some(family) = &self.columns.font_family {
            style.font_family = family.clone().into();
        }
        if let Some(weight) = self.columns.font_weight {
            style.font_weight = FontWeight(f32::from(weight.clamp(100, 900)));
        }
        let size = self.columns.font_size.map_or_else(
            || style.font_size.to_pixels(window.rem_size()),
            |v| px(f32::from(v.clamp(8, 48))),
        );
        let offset = usize::from(self.has_parent_row());
        let mut widest = px(0.);
        for index in range {
            let Some(i) = index.checked_sub(offset) else {
                continue;
            };
            let entry = &self.entries[i];
            let name = self.entry_name(&entry.path, entry.kind == Kind::Folder);
            let mut run = style.to_run(name.len());
            let selection = self.options.selection;
            let role = match (
                self.selected == Some(Row::Entry(i)),
                self.marked.contains(&entry.path),
            ) {
                (true, true) => Some(selection.both),
                (true, false) => Some(selection.cursor),
                (false, true) => Some(selection.marked),
                _ => None,
            };
            if let Some(role) = role {
                run.font.weight = match role.weight {
                    Weight::Normal => FontWeight::NORMAL,
                    Weight::Semibold => FontWeight::SEMIBOLD,
                    Weight::Bold => FontWeight::BOLD,
                };
                if role.mono {
                    run.font.family = cx.theme().mono_font_family.clone();
                }
            }
            widest = widest.max(
                window
                    .text_system()
                    .shape_line(name, size, &[run], None)
                    .width,
            );
        }
        // Padding, icon, gap, the cursor outline and a little breathing room.
        widest.ceil() + window.rem_size() * 2.75 + px(4.)
    }

    pub(super) fn brief_view(
        &self,
        count: usize,
        width: Pixels,
        height: Pixels,
        row_height: Pixels,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let rows = (((height - px(10.)) / row_height).floor() as usize).max(1);
        let resized = self.table.brief_rows.replace(rows) != rows;
        let cols = count.div_ceil(rows).max(1);
        let visible = (width / px(f32::from(self.set().brief_width)))
            .floor()
            .max(1.);
        let base = (width / visible).max(px(1.));
        let scroll = &self.table.brief_scroll;
        let mut layout = self.table.brief_layout.borrow_mut();
        if resized || layout.edges.len() != cols + 1 || layout.base != base {
            layout.reset(cols, base);
        }
        let cursor = match self.selected {
            Some(Row::Entry(i)) => i + usize::from(self.has_parent_row()),
            _ => 0,
        };
        let column = (cursor / rows).min(cols - 1);
        let same_height = self.table.restored_rows.take() == Some(rows);
        let reveal = self.table.reveal.replace(false)
            || (!same_height && (resized || scroll.bounds().size.width != width));
        let mut left = (-scroll.offset().x).clamp(px(0.), (layout.edges[cols] - width).max(px(0.)));
        if reveal {
            left = layout.reveal(column, left, width);
        }
        let anchor = layout.column(left);
        let within = left - layout.edges[anchor];
        let first = anchor.saturating_sub(1);
        let end = (layout.column(left + width) + 2).min(cols);
        layout.fit(first..end, |column| {
            let begin = column * rows;
            self.brief_measure(begin..(begin + rows).min(count), window, cx)
        });
        // Expanding a column to the left must not move the initial visible row.
        left = layout.edges[anchor] + within;
        if reveal {
            left = layout.reveal(column, left, width);
        }
        let total_width = layout.edges[cols];
        let overflow = (total_width - width).max(px(0.));
        left = left.clamp(px(0.), overflow);
        if scroll.offset().x != -left {
            scroll.set_offset(point(-left, px(0.)));
        }
        let first_visible = layout.column(left + px(0.5));
        let last_visible = layout.column(left + width - px(0.5));
        self.table
            .brief_page
            .set(rows * (last_visible.saturating_sub(first_visible) + 1));
        let first = first_visible.saturating_sub(1);
        let end = (last_visible + 2).min(cols);
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id("brief-files")
                    .test_support()
                    .size_full()
                    .overflow_x_scroll()
                    .track_scroll(scroll)
                    .on_scroll(cx.listener(move |pane, event: &ScrollEvent, _, cx| {
                        let delta = event.delta.pixel_delta(base / 3.);
                        let x = if delta.x != px(0.) { delta.x } else { delta.y };
                        let scroll = &pane.table.brief_scroll;
                        scroll.set_offset(point(
                            (scroll.offset().x + x).clamp(-overflow, px(0.)),
                            px(0.),
                        ));
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .relative()
                            .w(total_width)
                            .h_full()
                            .children((first..end).map(|column| {
                                let begin = column * rows;
                                div()
                                    .absolute()
                                    .left(layout.edges[column])
                                    .w(layout.edges[column + 1] - layout.edges[column])
                                    .h_full()
                                    .flex()
                                    .flex_col()
                                    .children(
                                        (begin..(begin + rows).min(count))
                                            .map(|ix| self.item_row(ix, cx)),
                                    )
                            })),
                    ),
            )
            .horizontal_scrollbar(scroll)
    }

    pub(crate) fn brief_page_size(&self) -> usize {
        self.table.brief_page.get().max(1)
    }

    pub(crate) fn step_column(&mut self, right: bool, cx: &mut Context<Self>) {
        let offset = usize::from(self.has_parent_row());
        let position = match self.selected {
            Some(Row::Entry(i)) => i + offset,
            _ => 0,
        };
        let count = self.entries.len() + offset;
        let stride = self.table.brief_rows.get().max(1);
        let col = position / stride;
        if count == 0 {
            return;
        }
        let ix = if !right && col == 0 {
            0
        } else if right && (col + 1) * stride >= count {
            count - 1
        } else if right {
            (position + stride).min(count - 1)
        } else {
            position - stride
        };
        if let Some(i) = ix.checked_sub(offset) {
            self.select(i, cx);
        } else if self.can_parent() {
            self.choose(Row::Parent, cx);
        } else if !self.entries.is_empty() {
            self.select(0, cx);
        }
    }
}
