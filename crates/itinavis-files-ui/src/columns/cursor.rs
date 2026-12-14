//! A single moving cursor below the text. Row hit boxes and selection state
//! follow the input immediately, even during key repeat.
use super::*;
use gpui_kit::base::{Transition, TransitionState};
use std::rc::Rc;

#[derive(Default, Clone, Copy)]
struct Target {
    bounds: Bounds<Pixels>,
    fill: Hsla,
    outline: Hsla,
    radius: Pixels,
}

#[derive(Default)]
pub(super) struct Cursor {
    target: Rc<Cell<Option<Target>>>,
    motion: Rc<std::cell::RefCell<Motion>>,
}

#[derive(Default)]
struct Motion {
    last: Option<Bounds<Pixels>>,
    row: Option<Row>,
    y: TransitionState<Pixels>,
}

impl Cursor {
    pub(super) fn measure(&self, row: Div, fill: Hsla, outline: Hsla, radius: Pixels) -> Div {
        let target = self.target.clone();
        row.relative()
            .bg(Hsla::transparent_black())
            .border_color(Hsla::transparent_black())
            .child(
                canvas(
                    move |bounds, _, _| {
                        // Absolute children start inside the transparent one-pixel row outline.
                        target.set(Some(Target {
                            bounds: bounds.dilate(px(1.)),
                            fill,
                            outline,
                            radius,
                        }));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }

    pub(super) fn layer(&self, row: Option<Row>) -> impl IntoElement + use<> {
        let clear = self.target.clone();
        let target = self.target.clone();
        let motion = self.motion.clone();
        canvas(
            move |_, _, _| clear.set(None),
            move |clip, _, win, cx| {
                let mut state = motion.borrow_mut();
                let Some(Target {
                    mut bounds,
                    fill,
                    outline,
                    radius,
                }) = target.take()
                else {
                    *state = Motion::default();
                    return;
                };
                // Snap on scrolling, a page jump, column change or resize.
                if state.last.replace(bounds).is_some_and(|last| {
                    last.size != bounds.size
                        || last.left() != bounds.left()
                        || (state.row == row && last.top() != bounds.top())
                        || (last.top() - bounds.top()).abs() > bounds.size.height * 2.1
                }) {
                    state.y = TransitionState::default();
                }
                state.row = row;
                let policy = Transition::new(Duration::from_millis(78));
                bounds.origin.y = state.y.sample(bounds.top(), policy, win, cx).value;
                win.with_content_mask(Some(ContentMask { bounds: clip }), |win| {
                    win.paint_quad(quad(
                        bounds,
                        radius,
                        fill,
                        px(1.),
                        outline,
                        BorderStyle::Solid,
                    ));
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
