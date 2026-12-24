use super::*;
use gpui_kit::component::scroll::ScrollbarHandle;
use itinavis_ui_components::strip::{scroll_strip, strip_scrollbar};

#[derive(Clone, Default)]
pub(in crate::tabs) struct TabScroll {
    position: Rc<Cell<Pixels>>,
    manual: Rc<Cell<bool>>,
    hovered: Rc<Cell<bool>>,
    viewport: Rc<Cell<Bounds<Pixels>>>,
    pub(super) stride: Pixels,
    pub(super) room: Pixels,
    overflow: Pixels,
}

impl TabScroll {
    pub(super) fn preview(&self) -> Self {
        Self {
            position: Rc::new(Cell::new(self.position.get())),
            manual: Rc::new(Cell::new(self.manual.get())),
            ..Default::default()
        }
    }

    pub(in crate::tabs) fn reveal_active(&self) {
        self.manual.set(false);
    }

    // Only the two edge slots can be clipped. Keep the fractional remainder
    // in the actual layout so painting, clicks and drop geometry all move together.
    pub(super) fn page(
        &self,
        total: usize,
        limit: usize,
        room: Pixels,
        fixed: bool,
        reveal: std::ops::Range<usize>,
        rem: Pixels,
    ) -> (Self, usize, Pixels) {
        let room = room.max(px(1.));
        let mut stride = (room + TAB_GAP) / limit as f32;
        if fixed {
            stride = stride.min(rem * FIXED_WIDTH + TAB_GAP);
        }
        let overflow = if total > limit {
            (stride * total as f32 - TAB_GAP - room).max(px(0.))
        } else {
            px(0.)
        };
        let mut offset = self.position.get().min(overflow);
        if !self.manual.get() {
            let first = (stride * reveal.end as f32 - TAB_GAP - room).clamp(px(0.), overflow);
            let last = (stride * reveal.start as f32).min(overflow);
            offset = offset.clamp(first.min(last), last);
        }
        if overflow == px(0.) {
            self.reveal_active();
            self.hovered.set(false);
        }
        self.position.set(offset);
        let from = ((offset + px(0.001)) / stride).floor() as usize;
        let leading = offset - stride * from as f32;
        (
            Self {
                stride,
                room,
                overflow,
                ..self.clone()
            },
            from,
            leading,
        )
    }

    pub(super) fn wrap(
        self,
        group: PaneId,
        strip: AnyElement,
        bottom: bool,
        cx: &Context<Workspace>,
    ) -> AnyElement {
        if self.overflow == px(0.) {
            return strip;
        }
        let bounds = self.viewport.clone();
        let hovered = self.hovered.clone();
        let scroll = strip_scrollbar(
            ("tab-scroll", group),
            &self,
            bottom,
            hovered.get() || cx.has_active_drag(),
        );
        div()
            .id(("tab-viewport", group))
            .size_full()
            .relative()
            .on_prepaint(move |area, _, _| bounds.set(area))
            .on_hover(cx.listener(move |_, over: &bool, _, cx| {
                if hovered.replace(*over) != *over {
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(move |_, e: &ScrollEvent, win, cx| {
                if scroll_strip(&self, e, win) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(strip)
            .child(scroll)
            .into_any_element()
    }
}

impl ScrollbarHandle for TabScroll {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.viewport.get()
    }
    fn content_size(&self) -> Size<Pixels> {
        size(
            self.viewport.get().size.width + self.overflow,
            self.viewport.get().size.height,
        )
    }
    fn offset(&self) -> Point<Pixels> {
        point(-self.position.get(), px(0.))
    }
    fn set_offset(&self, offset: Point<Pixels>) {
        self.manual.set(true);
        self.position.set((-offset.x).clamp(px(0.), self.overflow));
    }
}
