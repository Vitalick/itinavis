use super::*;
use gpui_kit::component::{menu::DropdownMenu, scroll::ScrollableElement, tooltip::Tooltip};

impl FileColors {
    /// Text and fill for the active row. A solid cursor has its own text
    /// color, whereas marked rows use the ordinary background for text.
    pub fn row_colors(
        self,
        selected: bool,
        marked: bool,
        cx: &App,
    ) -> (Option<Hsla>, Option<Hsla>) {
        let text = |value: Option<u32>| value.map_or(cx.theme().background, |v| rgb(v).into());
        let fill = |value: Option<u32>| {
            value
                .or(self.foreground)
                .map_or(cx.theme().foreground, |v| rgb(v).into())
        };
        if selected && self.inverse_cursor {
            return (
                Some(text(self.cursor_text.or(self.background))),
                Some(fill(self.cursor)),
            );
        }
        if marked && self.inverse_selection {
            return (Some(text(self.background)), Some(fill(self.marked)));
        }
        let outline = selected && self.cursor.is_some();
        let ink = if marked {
            self.marked
        } else if outline {
            self.foreground
        } else {
            None
        };
        (
            ink.map(|v| rgb(v).into()),
            outline.then(|| text(self.background)),
        )
    }
}

impl FilePane {
    fn colors(&self, cx: &App) -> FileColors {
        if cx.theme().is_dark() {
            self.columns.dark
        } else {
            self.columns.light
        }
    }

    pub(crate) fn ink(&self, selected: bool, marked: bool, cx: &App) -> Option<Hsla> {
        self.colors(cx).row_colors(selected, marked, cx).0
    }

    pub(crate) fn file_style(&self, row: Div, selected: bool, marked: bool, cx: &App) -> Div {
        let c = self.colors(cx);
        let (ink, background) = c.row_colors(selected, marked, cx);
        row.when_some(background, |d, b| {
            d.bg(if self.active { b } else { b.opacity(0.65) })
        })
        .when_some(ink, |d, color| d.text_color(color))
        .when_some(
            c.cursor.filter(|_| selected && !c.inverse_cursor),
            |d, color| d.border_color(rgb(color)),
        )
    }

    fn row_content(
        &self,
        entry: &Entry,
        name: SharedString,
        selected: bool,
        marked: bool,
        cx: &App,
    ) -> Div {
        let style = self.options.selection;
        let folder = entry.kind == Kind::Folder;
        let title = style
            .name(name, selected, marked, entry.hidden, cx)
            .when_some(self.ink(selected, marked, cx), |d, color| {
                d.text_color(color)
            });
        div()
            .flex()
            .min_w_0()
            .flex_1()
            .h_full()
            .px_2()
            .items_center()
            .gap_1()
            .child(
                self.options
                    .icon(folder, entry.hidden, entry.system, marked, cx),
            )
            .child(title)
    }

    fn cells(&self, mut make: impl FnMut(usize, &Column, Pixels) -> AnyElement) -> Div {
        let mut row = div().flex().items_center().min_w_0().size_full();
        let mut fields = self
            .set()
            .fields
            .iter()
            .enumerate()
            .filter(|(_, field)| field.visible);
        if self.set().pin_name
            && let Some((ix, field)) = fields.next()
        {
            row = row.child(make(ix, field, self.table.pinned_width.get()));
        }
        row.child(
            div().flex_1().min_w_0().h_full().overflow_hidden().child(
                div()
                    .relative()
                    .left(self.table.offset.get())
                    .flex()
                    .items_center()
                    .h_full()
                    .children(fields.map(|(ix, f)| make(ix, f, px(f32::from(f.width))))),
            ),
        )
    }

    pub(crate) fn row_cells(
        &self,
        entry: &Entry,
        name: SharedString,
        selected: bool,
        marked: bool,
        cx: &Context<Self>,
    ) -> Div {
        let size = || {
            self.size_state(entry)
                .or_else(|| values::value(entry, "size", self.options.exact_bytes))
        };
        if self.brief() || self.navigation() == Navigation::Columns {
            return self
                .row_content(entry, name, selected, marked, cx)
                .when(!self.brief(), |d| {
                    d.when_some(size(), |d, size| d.child(div().text_xs().child(size)))
                })
                .when(
                    entry.kind == Kind::Folder && self.navigation() == Navigation::Columns,
                    |d| d.child(Icon::new(assets::IconName::ChevronRight).small()),
                );
        }
        self.cells(|_, field, width| {
            let cell = div()
                .id(SharedString::from(field.id.clone()))
                .flex_none()
                .h_full()
                .w(width)
                .flex()
                .items_center();
            if field.id == "name" {
                return cell
                    .child(self.row_content(entry, name.clone(), selected, marked, cx))
                    .into_any_element();
            }
            let value = if field.id == "size" {
                size()
            } else {
                values::value(entry, &field.id, self.options.exact_bytes)
            };
            let missing = value.is_none();
            let text = value.unwrap_or_else(|| label("field_none"));
            cell.px_1()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(field.id == "size", |d| d.text_right())
                        .when(missing && self.ink(selected, marked, cx).is_none(), |d| {
                            d.text_color(cx.theme().muted_foreground)
                        })
                        .child(text.clone()),
                )
                .when(
                    text.chars().count() as f32 * 8. > f32::from(width),
                    |cell| cell.tooltip(move |win, cx| Tooltip::new(text.clone()).build(win, cx)),
                )
                .into_any_element()
        })
    }

    pub(crate) fn render_listing(
        &self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let message = if self.history.is_empty() && self.load.is_some() {
            Some(label("loading"))
        } else if self.entries.is_empty() && !self.hidden.is_empty() {
            Some(label("no_match"))
        } else if self.entries.is_empty() && self.error.is_none() {
            Some(label("empty"))
        } else {
            None
        };
        let finder = self.navigation() == Navigation::Columns;
        let brief = self.brief();
        let height = window.rem_size() * 2.;
        let header = self.options.column_header && size.height >= window.rem_size() * 6.5;
        let width = size.width;
        // The menu at the right edge of the header must never cover the last resize handle.
        let mut content = if header && !finder && !brief {
            height * 2.
        } else {
            px(0.)
        };
        if !finder && !brief {
            let other_fields = self
                .set()
                .fields
                .iter()
                .any(|f| f.id != "name" && f.visible);
            for field in self.set().fields.iter().filter(|f| f.visible) {
                let mut field_width = px(f32::from(field.width));
                if field.id == "name" && self.set().pin_name {
                    let limit = if other_fields {
                        width * 0.6
                    } else {
                        width - content
                    };
                    field_width = field_width.min(limit.max(px(84.)));
                    self.table.pinned_width.set(field_width);
                }
                content += field_width;
            }
        }
        let scroll = &self.table.detail_scroll;
        let overflow = (content - width).max(px(0.));
        let offset = scroll.offset().x.clamp(-overflow, px(0.));
        self.table.offset.set(offset);
        let count = self.entries.len() + usize::from(self.has_parent_row());
        let list = div()
            .id("entries")
            .role(Role::ListBox)
            .aria_label(self.path_label(&self.folder.path))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .relative()
            .when_some(self.columns.font_family.clone(), |d, f| d.font_family(f))
            .when_some(self.columns.font_size, |d, size| {
                d.text_size(px(f32::from(size.clamp(8, 48))))
            })
            .when_some(self.columns.font_weight, |d, w| {
                d.font_weight(FontWeight(f32::from(w.clamp(100, 900))))
            })
            .when_some(self.colors(cx).foreground, |d, c| d.text_color(rgb(c)));
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .when_some(self.colors(cx).background, |d, c| d.bg(rgb(c)))
            .when(header, |d| d.child(self.field_header(cx)))
            .when(message.is_some() && self.has_parent_row(), |d| {
                d.child(self.parent_row(&self.folder.path, true, cx))
            })
            .child(if let Some(message) = message {
                div()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .text_color(cx.theme().muted_foreground)
                    .child(message)
                    .into_any_element()
            } else if brief {
                let body_height = size.height - if header { height } else { px(0.) };
                let row_height = (window.rem_size() * if self.options.compact { 1.5 } else { 2. })
                    .max(self.min_row_height());
                list.child(self.brief_view(count, width, body_height, row_height, cx))
                    .into_any_element()
            } else {
                list.child(
                    uniform_list(
                        "files",
                        count,
                        cx.processor(|pane, range: Range<usize>, _, cx| {
                            range.map(|ix| pane.item_row(ix, cx)).collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&self.scroll)
                    .size_full(),
                )
                .vertical_scrollbar(&self.scroll)
                .into_any_element()
            })
            .when(overflow > px(0.), |d| {
                d.on_scroll(cx.listener(move |pane, event: &ScrollEvent, _, cx| {
                    let delta = event.delta.pixel_delta(px(30.));
                    let x = if event.modifiers.shift && delta.x == px(0.) {
                        delta.y
                    } else {
                        delta.x
                    };
                    if x != px(0.) {
                        let scroll = &pane.table.detail_scroll;
                        scroll.set_offset(point(
                            (scroll.offset().x + x).clamp(-overflow, px(0.)),
                            px(0.),
                        ));
                        cx.notify();
                        cx.stop_propagation();
                    }
                }))
                .child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .h_2()
                        .w_full()
                        .child(
                            div()
                                .id("column-scroll")
                                .test_support()
                                .overflow_x_scroll()
                                .track_scroll(scroll)
                                .size_full()
                                .child(div().w(content).h_1()),
                        )
                        .horizontal_scrollbar(scroll),
                )
            })
    }

    pub(crate) fn min_row_height(&self) -> Pixels {
        self.columns
            .font_size
            .map_or(px(0.), |font| px(f32::from(font.clamp(8, 48)) * 1.45 + 4.))
    }

    fn brief_view(
        &self,
        count: usize,
        width: Pixels,
        height: Pixels,
        row_height: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let rows = (((height - px(10.)) / row_height).floor() as usize).max(1);
        let resized = self.table.brief_rows.replace(rows) != rows;
        let cols = count.div_ceil(rows);
        // Fit whole columns. Revealing a row should never leave a sliver of
        // the adjacent column visible or hide the rightmost file name.
        let visible = (width / px(f32::from(self.set().brief_width)))
            .floor()
            .max(1.);
        let column_width = (width / visible).max(px(1.));
        let total_width = column_width * cols as f32;
        let overflow = (total_width - width).max(px(0.));
        let scroll = &self.table.brief_scroll;
        let mut left = (-scroll.offset().x).clamp(px(0.), overflow);
        let same_height = self.table.restored_rows.take() == Some(rows);
        if self.table.reveal.replace(false)
            || (!same_height && (resized || scroll.bounds().size.width != width))
        {
            let index = match self.selected {
                Some(Row::Entry(i)) => i + usize::from(self.has_parent_row()),
                _ => 0,
            };
            let at = column_width * (index / rows) as f32;
            left = left
                .min(at)
                .max(at + column_width - width)
                .clamp(px(0.), overflow);
        }
        if scroll.offset().x != -left {
            scroll.set_offset(point(-left, px(0.)));
        }
        // Virtualize in whole columns, including a one-column overscan margin.
        let first = ((left / column_width).floor() as usize).saturating_sub(1);
        let end = (((left + width) / column_width).ceil() as usize + 1).min(cols);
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
                        let delta = event.delta.pixel_delta(column_width / 3.);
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
                                    .left(column_width * column as f32)
                                    .w(column_width)
                                    .h_full()
                                    .flex()
                                    .flex_col()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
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
        let width = self.table.brief_scroll.bounds().size.width;
        let visible = (width / px(f32::from(self.set().brief_width))).floor() as usize;
        self.table.brief_rows.get().max(1) * visible.max(1)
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

    fn field_header(&self, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let simple = self.brief() || self.navigation() == Navigation::Columns;
        div()
            .h_8()
            .flex_shrink_0()
            .min_w_0()
            .flex()
            .items_center()
            .bg(cx.theme().list_head)
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .child(if simple {
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .children([("name", false), ("size", true)].map(|(key, size)| {
                                Button::new(key)
                                    .ghost()
                                    .small()
                                    .label(label(key))
                                    .on_click(cx.listener(move |p, _, _, cx| p.sort(size, cx)))
                            }))
                            .into_any_element()
                    } else {
                        self.cells(|ix, field, width| self.header_cell(ix, field, width, cx))
                            .into_any_element()
                    }),
            )
            .when(self.navigation() != Navigation::Columns, |d| {
                d.child(
                    Button::new("list-mode")
                        .small()
                        .ghost()
                        .icon(if self.brief() {
                            assets::IconName::List
                        } else {
                            assets::IconName::Columns3
                        })
                        .accessibility_label(label(if self.brief() {
                            "detail_mode"
                        } else {
                            "menu_brief"
                        }))
                        .tooltip(if self.brief() {
                            format!("{} · Ctrl+F2", label("detail_mode"))
                        } else {
                            format!("{} · Ctrl+F1", label("menu_brief"))
                        })
                        .on_click(cx.listener(|pane, _, _, cx| {
                            cx.emit(PaneEvent::Activate);
                            pane.toggle_brief(cx);
                        })),
                )
            })
            .child(
                Button::new("columns-menu")
                    .ghost()
                    .small()
                    .icon(assets::IconName::Settings)
                    .accessibility_label(label("field_menu"))
                    .tooltip(label("field_menu"))
                    .dropdown_menu(move |menu, _, cx| {
                        let Some(entity) = owner.upgrade() else {
                            return menu;
                        };
                        entity.read(cx).column_menu(menu, owner.clone())
                    }),
            )
    }
}
