use super::*;
use gpui_kit::component::{scroll::ScrollableElement, tooltip::Tooltip};
use itinavis_ui_components::DropdownMenu;

impl ColumnSet {
    /// Resolve widths once per listing, independently of the visible row count.
    /// Only the view grows. Saved widths remain the baseline when the pane shrinks.
    fn layout_widths(&self, available: Pixels, widths: &mut Vec<Pixels>) -> Pixels {
        let many = self.fields.iter().any(|f| f.visible && f.id != "name");
        let name_limit = if many { available * 0.6 } else { available }.max(px(84.));
        let mut total = px(0.);
        let mut weight = 0.;
        widths.clear();
        for field in &self.fields {
            let mut width = if field.visible {
                px(f32::from(field.width))
            } else {
                px(0.)
            };
            if self.pin_name && field.id == "name" {
                width = width.min(name_limit);
            }
            widths.push(width);
            total += width;
            weight += field.weight();
        }
        // A split pane can be just short of the default set. Share a small
        // deficit across flexible fields, keeping dates and byte sizes intact.
        // Below that threshold use the ordinary horizontal scrollbar.
        if total > available {
            let flexible =
                |f: &Column| f.weight() > 0. && !matches!(f.id.as_str(), "modified" | "size");
            let room = self
                .fields
                .iter()
                .zip(widths.iter())
                .filter(|(field, _)| flexible(field))
                .map(|(_, width)| *width)
                .sum::<Pixels>();
            if total - available <= room * 0.2 {
                let mut left = room;
                let mut deficit = total - available;
                for (field, width) in self.fields.iter().zip(widths) {
                    if !flexible(field) {
                        continue;
                    }
                    let by = if left == *width {
                        deficit
                    } else {
                        (deficit * (*width / left)).round().min(deficit)
                    };
                    left -= *width;
                    *width -= by;
                    deficit -= by;
                }
                return available;
            }
        }
        if total >= available || weight == 0. {
            return total;
        }
        // Round successive boundaries, assigning the remainder to the last
        // flexible field so fractional pane sizes never cause a scrollbar.
        let mut spare = available - total;
        for (field, width) in self.fields.iter().zip(widths) {
            let share = field.weight();
            if share == 0. {
                continue;
            }
            if share == weight {
                *width += spare;
                break;
            }
            let mut extra = (spare * (share / weight)).round().min(spare);
            if self.pin_name && field.id == "name" {
                extra = extra.min(name_limit - *width);
            }
            *width += extra;
            spare -= extra;
            weight -= share;
        }
        available
    }
}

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
    pub(super) fn colors(&self, cx: &App) -> FileColors {
        if cx.theme().is_dark() {
            self.columns.dark
        } else {
            self.columns.light
        }
    }

    pub(crate) fn ink(&self, selected: bool, marked: bool, cx: &App) -> Option<Hsla> {
        self.colors(cx).row_colors(selected, marked, cx).0
    }

    // Custom and inverse cursors rely on a paired foreground and background.
    // Keep those synchronous, as well as the lone parent of an empty folder.
    fn animate_cursor(&self, cx: &App) -> bool {
        let colors = self.colors(cx);
        self.active
            && self.layout() == FileLayout::List
            && !self.entries.is_empty()
            && !cx.reduce_motion()
            && colors.cursor.is_none()
            && !colors.inverse_cursor
            && !colors.inverse_selection
            && colors.marked.is_none()
    }

    pub(crate) fn file_style(&self, ix: usize, selected: bool, marked: bool, cx: &App) -> Div {
        let c = self.colors(cx);
        let (ink, background) = c.row_colors(selected, marked, cx);
        let theme = cx.theme();
        let design = self.design();
        let radius = match design {
            FileDesign::Classic => theme.radius_tokens().none,
            FileDesign::Explorer => theme.radius_tokens().sm,
            FileDesign::Finder | FileDesign::Places => theme.radius_tokens().md,
        };
        let role = self.options.selection.role(selected, marked);
        let clear = Hsla::transparent_black();
        let mut outline = if selected {
            SelectionStyle::outline(self.active, cx)
        } else {
            clear
        };
        // Preserve user-defined selection styles and imported foreground/fill
        // pairs. Only the stock roles take on the file browser's accent.
        let fill = if let Some(style) = role {
            if design != FileDesign::Classic
                && c == FileColors::default()
                && role == SelectionStyle::default().role(selected, marked)
            {
                let accent = appearance::file_accent(cx);
                let alpha = match (design, selected, marked) {
                    (_, true, true) => 0.32,
                    (_, false, true) => 0.19,
                    (FileDesign::Finder, _, _) => 0.23,
                    _ => 0.13,
                };
                if selected && self.active {
                    outline = accent.opacity(if marked { 0.76 } else { 0.44 });
                }
                accent.opacity(if self.active { alpha } else { alpha * 0.56 })
            } else {
                SelectionStyle::surface(style, self.active, cx)
            }
        } else if design == FileDesign::Finder
            && c.background.is_none()
            && self.layout() == FileLayout::List
            && !self.brief()
            && ix % 2 == 1
        {
            theme
                .foreground
                .opacity(if theme.is_dark() { 0.055 } else { 0.045 })
        } else {
            clear
        };
        let row = div().border_1().rounded(radius).border_color(outline);
        let row = if selected && self.animate_cursor(cx) {
            self.table.cursor.measure(row, fill, outline, radius)
        } else {
            row.when(fill != clear, |d| d.bg(fill))
        };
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
        cx: &Context<Self>,
    ) -> Div {
        let style = self.options.selection;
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
            .child(self.entry_icon(entry, marked, 1., cx))
            .child(self.editable_name(Some(entry), title, cx))
    }

    fn cells(&self, mut make: impl FnMut(usize, &Column, Pixels) -> AnyElement) -> Div {
        let mut row = div().flex().items_center().min_w_0().size_full();
        let widths = self.table.widths.borrow();
        let mut fields = self
            .set()
            .fields
            .iter()
            .enumerate()
            .filter(|(_, field)| field.visible);
        if self.set().pin_name
            && let Some((ix, field)) = fields.next()
        {
            row = row.child(make(ix, field, widths[ix]));
        }
        // Brief mode has its own file scroller. Only its header follows the
        // detail columns, including a pinned name and off-screen sort keys.
        if self.brief() {
            let scroll = &self.table.detail_scroll;
            let width = fields.clone().map(|(ix, _)| widths[ix]).sum::<Pixels>();
            return row.child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .id("brief-header")
                            .test_support()
                            .overflow_x_scroll()
                            .track_scroll(scroll)
                            .size_full()
                            .child(
                                div()
                                    .flex()
                                    .w(width)
                                    .h_full()
                                    .items_center()
                                    .children(fields.map(|(ix, f)| make(ix, f, widths[ix]))),
                            ),
                    )
                    .horizontal_scrollbar(scroll),
            );
        }
        row.child(
            div().flex_1().min_w_0().h_full().overflow_hidden().child(
                div()
                    .relative()
                    .left(self.table.offset.get())
                    .flex()
                    .items_center()
                    .h_full()
                    .children(fields.map(|(ix, f)| make(ix, f, widths[ix]))),
            ),
        )
    }

    pub(crate) fn parent_row_cells(&self, name: Div, size: Option<String>) -> Div {
        let size = size.map(|text| {
            div()
                .id("current-folder-size")
                .test_support()
                .truncate()
                .text_right()
                .child(text)
        });
        if self.brief()
            || self.navigation() == Navigation::Columns
            || !self
                .set()
                .fields
                .iter()
                .any(|f| f.visible && f.id == "size")
        {
            return name.children(size);
        }
        let mut name = Some(name);
        let mut size = size;
        self.cells(|_, field, width| {
            let cell = div().flex_none().h_full().w(width).flex().items_center();
            match field.id.as_str() {
                "name" => cell.children(name.take()),
                "size" => cell
                    .px_1()
                    .children(size.take().map(|d| d.flex_1().min_w_0())),
                _ => cell,
            }
            .into_any_element()
        })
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
        self.cells(|ix, field, width| {
            let cell = div()
                .id(("field-value", ix))
                .test_support()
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
                self.column_value(entry, &field.id)
            };
            let missing = value.is_none();
            let text = value.unwrap_or_else(|| label("columns.none"));
            cell.px_1()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(field.id == "size", |d| d.text_right())
                        .when(
                            (missing && self.ink(selected, marked, cx).is_none())
                                || (self.design() == FileDesign::Finder
                                    && self.colors(cx) == FileColors::default()
                                    && !selected
                                    && !marked),
                            |d| d.text_color(cx.theme().muted_foreground),
                        )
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
        cx: &mut Context<Self>,
    ) -> Div {
        let message = if self.history.is_empty() && self.load.is_some() {
            self.loading_message()
                .is_none()
                .then(|| label("status.loading"))
        } else if self.entries.is_empty() && !self.hidden.is_empty() {
            Some(label("filter.no_match"))
        } else if self.entries.is_empty() && self.error.is_none() {
            Some(label("files.empty"))
        } else {
            None
        };
        if self.layout() != FileLayout::List {
            return self
                .folder_context(self.render_tiles(size, window, message, cx), cx)
                .size_full();
        }
        let finder = self.navigation() == Navigation::Columns;
        let brief = self.brief();
        let height = window.rem_size() * 2.;
        let header = self.options.column_header && size.height >= window.rem_size() * 6.5;
        // Finder leaves a little space around the ends of rounded rows.
        // Take it from the shared viewport so header and body stay aligned.
        let inset = if self.design() == FileDesign::Finder && !brief {
            window.rem_size() * 0.375
        } else {
            px(0.)
        };
        let width = (size.width - inset * 2.).max(px(0.));
        // The header starts at the same inset as the bordered file rows.
        // The classic header keeps a separate list-mode button. Other
        // designs expose the mode in their toolbar.
        let gutter = if header {
            let controls = if self.design() == FileDesign::Classic {
                3.
            } else {
                1.5
            };
            window.rem_size() * controls + px(1.)
        } else {
            px(2.)
        };
        let content = if finder {
            width
        } else {
            gutter
                + self
                    .set()
                    .layout_widths(width - gutter, &mut self.table.widths.borrow_mut())
        };
        let scroll = &self.table.detail_scroll;
        let overflow = (content - width).max(px(0.));
        let offset = scroll.offset().x.clamp(-overflow, px(0.));
        self.table.offset.set(offset);
        let count = self.entries.len() + usize::from(self.has_parent_row());
        let list = div()
            .id("entries")
            .map(|list| self.rectangle_selection(list, cx))
            .test_support()
            .role(Role::ListBox)
            .aria_label(self.path_label(&self.folder.path))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .relative()
            .when(self.animate_cursor(cx), |d| {
                d.child(self.table.cursor.layer(self.selected))
            })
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
            .when_some(self.colors(cx).background, |d, color| d.bg(rgb(color)))
            .when(header, |d| d.child(self.field_header(inset, cx)))
            .when(message.is_some() && self.has_parent_row(), |d| {
                let parent = self.parent_row(&self.folder.path, true, cx);
                if inset > px(0.) {
                    d.child(div().px(inset).child(parent))
                } else {
                    d.child(parent)
                }
            })
            .child(self.folder_context(
                if let Some(message) = message {
                    div()
                        .flex_1()
                        .min_h_0()
                        .p_3()
                        .text_color(cx.theme().muted_foreground)
                        .child(message)
                        .into_any_element()
                } else if brief {
                    let body_height = size.height - if header { height } else { px(0.) };
                    let row_height = (window.rem_size()
                        * if self.options.compact { 1.5 } else { 2. })
                    .max(self.min_row_height());
                    list.child(self.brief_view(count, width, body_height, row_height, window, cx))
                        .into_any_element()
                } else {
                    list.px(inset)
                        .child(
                            uniform_list(
                                "files",
                                count,
                                cx.processor(|pane, range: Range<usize>, _, cx| {
                                    pane.load_content_columns(range.clone(), cx);
                                    range.map(|ix| pane.item_row(ix, cx)).collect::<Vec<_>>()
                                }),
                            )
                            .track_scroll(&self.scroll)
                            .size_full(),
                        )
                        .vertical_scrollbar(&self.scroll)
                        .into_any_element()
                },
                cx,
            ))
            .when(!brief && overflow > px(0.), |d| {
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
                                .child(div().w(content + inset * 2.).h_1()),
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

    fn field_header(&self, inset: Pixels, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let simple = self.navigation() == Navigation::Columns;
        let design = self.design();
        design
            .column_header(cx)
            .pl(if simple { inset } else { inset + px(1.) })
            .pr(inset)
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
                                    .label(column_title(key))
                                    .on_click(cx.listener(move |p, _, _, cx| p.sort(size, cx)))
                            }))
                            .into_any_element()
                    } else {
                        self.cells(|ix, field, width| self.header_cell(ix, field, width, cx))
                            .into_any_element()
                    }),
            )
            .when(!simple && design == FileDesign::Classic, |d| {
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
                            "files.view.detail"
                        } else {
                            "menu.items.brief"
                        }))
                        .tooltip(if self.brief() {
                            format!(
                                "{} · {}",
                                label("files.view.detail"),
                                itinavis::shortcut("Ctrl+F2")
                            )
                        } else {
                            format!(
                                "{} · {}",
                                label("menu.items.brief"),
                                itinavis::shortcut("Ctrl+F1")
                            )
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
                    .accessibility_label(label("columns.editor.menu"))
                    .tooltip(label("columns.editor.menu"))
                    .dropdown_menu(move |menu, _, cx| {
                        let Some(entity) = owner.upgrade() else {
                            return menu;
                        };
                        entity.read(cx).column_menu(menu, owner.clone())
                    }),
            )
    }
}

impl FileDesign {
    pub(crate) fn column_header(self, cx: &App) -> Div {
        let theme = cx.theme();
        let edge = theme.table_row_border;
        let fill = match self {
            Self::Classic => theme
                .table_head
                .blend(edge.opacity(if theme.is_dark() { 0.54 } else { 0.40 }))
                .opacity(0.84),
            Self::Explorer => theme.table.opacity(0.94),
            Self::Finder => theme.table_head.opacity(0.84),
            Self::Places => theme.secondary.opacity(0.72),
        };
        div()
            .h_8()
            .flex_shrink_0()
            .min_w_0()
            .flex()
            .items_center()
            .border_t_1()
            .border_b_1()
            .border_color(edge.opacity(if self == Self::Classic { 0.80 } else { 0.60 }))
            .bg(fill)
            .text_xs()
            .text_color(if self == Self::Classic {
                theme.table_head_foreground
            } else {
                theme.muted_foreground
            })
    }
}
