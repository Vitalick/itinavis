use super::*;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarHandle, ScrollbarMode};

// The strip renders whole tab slots so insertions and hit tests keep their
// existing coordinates. Keep fractional offsets for trackpad gestures.
#[derive(Clone, Default)]
pub(in crate::tabs) struct TabScroll {
    position: Rc<Cell<f32>>,
    manual: Rc<Cell<bool>>,
    hovered: Rc<Cell<bool>>,
    viewport: Rc<Cell<Bounds<Pixels>>>,
    visible: usize,
    total: usize,
}

impl TabScroll {
    pub(super) fn preview(&self) -> Self {
        Self {
            position: Rc::new(Cell::new(self.position.get())),
            ..Default::default()
        }
    }

    pub(in crate::tabs) fn reveal_active(&self) {
        self.manual.set(false);
    }

    pub(super) fn page(
        &self,
        total: usize,
        limit: usize,
        first: usize,
        last: usize,
    ) -> (Self, usize) {
        let page = Self {
            total,
            visible: limit.min(total),
            ..self.clone()
        };
        let maximum = total.saturating_sub(limit);
        let mut offset = self.position.get().min(maximum as f32);
        if !self.manual.get() {
            offset = offset.clamp(first as f32, last as f32);
        }
        if maximum == 0 {
            self.reveal_active();
            self.hovered.set(false);
        }
        self.position.set(offset);
        (page, offset.round() as usize)
    }

    fn set_position(&self, offset: f32) {
        self.manual.set(true);
        self.position
            .set(offset.clamp(0., (self.total - self.visible) as f32));
    }

    pub(super) fn wrap(
        self,
        group: PaneId,
        strip: AnyElement,
        bottom: bool,
        cx: &Context<Workspace>,
    ) -> AnyElement {
        if self.visible == self.total {
            return strip;
        }
        let bounds = self.viewport.clone();
        let hovered = self.hovered.clone();
        let mode = if hovered.get() || cx.has_active_drag() {
            ScrollbarMode::Always
        } else {
            ScrollbarMode::Hover
        };
        let thickness = px(8.);
        let scroll = div()
            .id(("tab-scroll", group))
            .test_support()
            .absolute()
            .left_0()
            .when(bottom, |d| d.bottom_0())
            .when(!bottom, |d| d.top_0())
            .w_full()
            .h(thickness)
            .on_prepaint(move |area, _, _| bounds.set(area))
            .child(
                Scrollbar::horizontal(&self)
                    .id(("tab-thumb", group))
                    .mode(mode)
                    .styles(move |s| {
                        s.track(|t| t.width(thickness))
                            .thumb(|t| t.width(px(3.)).inset(px(1.)))
                            .thumb_hover(|t| t.width(px(6.)))
                            .thumb_active(|t| t.width(px(6.)))
                    }),
            );
        div()
            .id(("tab-viewport", group))
            .size_full()
            .relative()
            .on_hover(cx.listener(move |_, over: &bool, _, cx| {
                if hovered.replace(*over) != *over {
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(move |_, e: &ScrollEvent, win, cx| {
                let step = win.rem_size() * 2.;
                let delta = e.delta.pixel_delta(step);
                let distance = if delta.x.abs() > delta.y.abs() {
                    delta.x
                } else {
                    delta.y
                };
                self.set_position(self.position.get() - distance / step);
                cx.stop_propagation();
                cx.notify();
            }))
            .child(strip)
            .child(scroll)
            .into_any_element()
    }

    fn unit(&self) -> Pixels {
        self.viewport.get().size.width.max(px(1.)) / self.visible.max(1) as f32
    }
}

impl ScrollbarHandle for TabScroll {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.viewport.get()
    }
    fn content_size(&self) -> Size<Pixels> {
        size(
            self.unit() * self.total as f32,
            self.viewport.get().size.height,
        )
    }
    fn offset(&self) -> Point<Pixels> {
        point(-self.unit() * self.position.get(), px(0.))
    }
    fn set_offset(&self, offset: Point<Pixels>) {
        self.set_position(-offset.x / self.unit());
    }
}
