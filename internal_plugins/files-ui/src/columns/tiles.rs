//! Both icon views and the gallery strip render the same entry controls as
//! the list. Only visible tiles render, and only the gallery cursor reads data.
use super::*;
use gpui_kit::component::scroll::ScrollableElement;
use itinavis_viewer_ui::PreviewPane;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Tiles {
    grid: UniformListScrollHandle,
    strip: ScrollHandle,
    stride: Cell<usize>,
    viewport: Cell<Size<Pixels>>,
    compact_strip: Cell<bool>,
    page: Cell<usize>,
    create: Option<Box<dyn Fn() -> PreviewPane>>,
    preview: Option<(PathBuf, Entity<PreviewPane>)>,
}

impl FileLayout {
    pub fn icon_size(self) -> f32 {
        match self {
            Self::LargeIcons => 4.5,
            Self::SmallIcons | Self::Gallery => 2.25,
            Self::List => 1.,
        }
    }

    fn tile_width(self) -> f32 {
        if self == Self::LargeIcons { 8.5 } else { 6.5 }
    }
}

impl FilePane {
    pub fn set_gallery_factory(&mut self, create: impl Fn() -> PreviewPane + 'static) {
        if FileLayout::Gallery.available() {
            self.table.tiles.create = Some(Box::new(create));
        }
    }

    pub(crate) fn invalidate_gallery(&mut self) {
        self.table.tiles.preview = None;
    }

    /// Keep a decoder only for the current file. Releasing the preview
    /// cancels its pending task and releases any decoded image in GPUI.
    pub(crate) fn sync_gallery(&mut self, cx: &mut Context<Self>) {
        if self.layout() != FileLayout::Gallery || !self.ready() {
            self.table.tiles.preview = None;
            return;
        }
        let Some(path) = self.selected_file_path() else {
            self.table.tiles.preview = None;
            return;
        };
        if self
            .table
            .tiles
            .preview
            .as_ref()
            .is_some_and(|(key, _)| key == path)
        {
            return;
        }
        let file = self.folder.at(path.to_owned());
        self.table.tiles.preview = None;
        let path = file.path.clone();
        let preview = cx.new(|cx| {
            let mut view = self
                .table
                .tiles
                .create
                .as_ref()
                .map_or_else(|| PreviewPane::new(Arc::default()), |create| create());
            view.show(Some(file), cx);
            view
        });
        self.table.tiles.preview = Some((path, preview));
    }

    pub(crate) fn tile_content(
        &self,
        entry: Option<&Entry>,
        name: SharedString,
        selected: bool,
        marked: bool,
        cx: &Context<Self>,
    ) -> Div {
        let compact = self.layout() == FileLayout::Gallery && self.table.tiles.compact_strip.get();
        let size = if compact {
            1.
        } else {
            self.layout().icon_size()
        };
        let icon = if let Some(entry) = entry {
            self.entry_icon(entry, marked, size, cx)
        } else {
            div()
                .size(rems(self.options.icons.size(size).max(1.)))
                .child(
                    Icon::new(IconName::ArrowUp).size(rems(self.options.icons.size(size).max(1.))),
                )
        };
        div()
            .size_full()
            .flex()
            .when(!compact, |d| d.flex_col())
            .items_center()
            .justify_center()
            .gap_1()
            .px_1()
            .child(icon)
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_ellipsis_middle()
                    .text_center()
                    .when(compact, |d| d.min_w_0().flex_1())
                    .map(|name| {
                        self.options.selection.style_name(
                            name,
                            selected,
                            marked,
                            entry.is_some_and(|e| e.hidden),
                            cx,
                        )
                    })
                    .when_some(self.ink(selected, marked, cx), |d, color| {
                        d.text_color(color)
                    })
                    .child(name)
                    .map(|title| self.editable_name(entry, title, cx)),
            )
    }

    pub(crate) fn tile_page(&self) -> usize {
        self.table.tiles.page.get().max(1)
    }

    /// The grid is row-major. Horizontal movement and Insert remain a
    /// single entry, whereas Up/Down keep the current column if possible.
    pub fn step_vertical(&mut self, down: bool, extend: bool, cx: &mut Context<Self>) {
        let stride = if !self.is_computer()
            && matches!(
                self.layout(),
                FileLayout::SmallIcons | FileLayout::LargeIcons
            ) {
            self.table.tiles.stride.get().max(1)
        } else {
            1
        } as isize;
        let delta = if down { stride } else { -stride };
        if extend {
            self.extend_selection(delta, cx);
        } else {
            self.step(delta, cx);
        }
    }

    fn tile_cursor(&self) -> usize {
        match self.selected {
            Some(Row::Entry(i)) => i + usize::from(self.has_parent_row()),
            _ => 0,
        }
    }

    pub(super) fn render_tiles(
        &self,
        size: Size<Pixels>,
        window: &Window,
        message: Option<String>,
        cx: &Context<Self>,
    ) -> Div {
        let count = self.entries.len() + usize::from(self.has_parent_row());
        let rem = window.rem_size();
        let layout = self.layout();
        let width = rem * layout.tile_width();
        let height = rem * (self.options.icons.size(layout.icon_size()).max(1.) + 1.5)
            + self.min_row_height().max(rem * 1.5);
        let tiles = &self.table.tiles;
        let entries = div()
            .id("entries")
            .map(|list| self.rectangle_selection(list, cx))
            .test_support()
            .role(Role::ListBox)
            .aria_label(self.path_label(&self.folder.path))
            .relative()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .when_some(self.columns.font_family.clone(), |d, f| d.font_family(f))
            .when_some(self.columns.font_size, |d, n| {
                d.text_size(px(f32::from(n.clamp(8, 48))))
            })
            .when_some(self.columns.font_weight, |d, w| {
                d.font_weight(FontWeight(f32::from(w.clamp(100, 900))))
            })
            .when_some(self.colors(cx).foreground, |d, c| d.text_color(rgb(c)))
            .when_some(self.colors(cx).background, |d, c| d.bg(rgb(c)));
        let mut frame = div()
            .size_full()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .when_some(message, |d, text| {
                d.child(
                    div()
                        .px_3()
                        .py_1()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(text),
                )
            });
        if count == 0 {
            return frame;
        }
        if layout == FileLayout::Gallery {
            let compact = size.height < rem * 13.;
            tiles.compact_strip.set(compact);
            let height = if compact {
                (rem * 2.25).max(self.min_row_height())
            } else {
                height
            };
            let preview = div()
                .id("gallery-preview")
                .test_support()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .bg(cx.theme().sidebar.opacity(0.35))
                .border_b_1()
                .border_color(cx.theme().border)
                .map(|body| {
                    if let Some((_, preview)) = &tiles.preview {
                        body.child(preview.clone())
                    } else {
                        let (icon, title) = if let Some(entry) = self.current() {
                            (
                                self.entry_icon(entry, false, 5., cx),
                                self.entry_name(&entry.path, entry.kind == Kind::Folder),
                            )
                        } else {
                            let name = if self.on_parent() {
                                label("navigation.up")
                            } else {
                                label("viewer.pick")
                            };
                            (
                                div().child(Icon::new(IconName::ArrowUp).size(rems(3.))),
                                name.into(),
                            )
                        };
                        body.flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap_3()
                            .child(icon)
                            .child(div().w_full().px_3().text_center().truncate().child(title))
                    }
                });
            frame = frame.child(preview);
            return frame.child(
                entries
                    .h(height + px(10.))
                    .max_h(size.height)
                    .flex_shrink_0()
                    .child(self.gallery_strip(count, size.width, width, cx))
                    .horizontal_scrollbar(&tiles.strip),
            );
        }
        let stride = (size.width / width).floor().max(1.) as usize;
        let rows = count.div_ceil(stride);
        let same_stride = tiles.stride.replace(stride) == stride;
        let resized = tiles.viewport.replace(size) != size;
        tiles
            .page
            .set(stride * ((size.height / height).floor().max(1.) as usize));
        if self.table.reveal.replace(false) || !same_stride || resized {
            tiles
                .grid
                .scroll_to_item(self.tile_cursor() / stride, ScrollStrategy::Nearest);
        }
        frame.child(
            entries
                .flex_1()
                .child(
                    uniform_list(
                        "file-grid",
                        rows,
                        cx.processor(move |pane, range: Range<usize>, _, cx| {
                            range
                                .map(|row| {
                                    let start = row * stride;
                                    div().w_full().h(height).flex().children(
                                        (start..(start + stride).min(count)).map(|ix| {
                                            div()
                                                .flex_none()
                                                .h_full()
                                                .p_1()
                                                .w(relative(1. / stride as f32))
                                                .child(pane.item_row(ix, cx))
                                        }),
                                    )
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .size_full()
                    .track_scroll(&tiles.grid),
                )
                .vertical_scrollbar(&tiles.grid),
        )
    }

    fn gallery_strip(
        &self,
        count: usize,
        width: Pixels,
        tile: Pixels,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let tiles = &self.table.tiles;
        let tile = tile.min(width).max(px(1.));
        let scroll = &tiles.strip;
        let total = tile * count as f32;
        let overflow = (total - width).max(px(0.));
        let mut left = (-scroll.offset().x).clamp(px(0.), overflow);
        if self.table.reveal.replace(false) || scroll.bounds().size.width != width {
            let cursor = tile * self.tile_cursor() as f32;
            left = left
                .min(cursor)
                .max(cursor + tile - width)
                .clamp(px(0.), overflow);
        }
        if scroll.offset().x != -left {
            scroll.set_offset(point(-left, px(0.)));
        }
        tiles.page.set((width / tile).floor().max(1.) as usize);
        let first = ((left / tile).floor() as usize).saturating_sub(1);
        let end = (((left + width) / tile).ceil() as usize + 1).min(count);
        div()
            .id("gallery-strip")
            .test_support()
            .size_full()
            .overflow_x_scroll()
            .track_scroll(scroll)
            .on_scroll(cx.listener(move |pane, event: &ScrollEvent, _, cx| {
                let delta = event.delta.pixel_delta(tile / 3.);
                let x = if delta.x == px(0.) { delta.y } else { delta.x };
                let scroll = &pane.table.tiles.strip;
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
                    .w(total)
                    .h_full()
                    .children((first..end).map(|ix| {
                        div()
                            .absolute()
                            .left(tile * ix as f32)
                            .w(tile)
                            .h_full()
                            .px_1()
                            .pt_1()
                            .pb(px(10.))
                            .child(self.item_row(ix, cx))
                    })),
            )
    }
}
