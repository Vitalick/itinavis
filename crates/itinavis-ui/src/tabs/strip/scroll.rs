use super::*;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarHandle, ScrollbarMode};

// The strip renders whole tab slots so insertions and hit tests keep their
// existing coordinates. Keep fractional offsets for trackpad gestures.
#[derive(Clone, Default)]
pub(in crate::tabs) struct TabScroll {
    position: Rc<Cell<f32>>,
    manual: Rc<Cell<bool>>,
    viewport: Rc<Cell<Bounds<Pixels>>>,
    visible: usize,
    total: usize,
}

impl TabScroll {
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
        let scroll = div()
            .id(("tab-scroll", group))
            .test_support()
            .relative()
            .w_full()
            .h_3()
            .flex_none()
            .on_prepaint(move |area, _, _| bounds.set(area))
            .child(
                Scrollbar::horizontal(&self)
                    .id(("tab-thumb", group))
                    .mode(ScrollbarMode::Always),
            );
        div()
            .id(("tab-viewport", group))
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(cx.theme().tab_bar)
            .when(bottom, |d| d.flex_col_reverse())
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
            .child(scroll)
            .child(strip)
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
