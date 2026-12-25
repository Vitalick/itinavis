use super::{PaneId, TabId, Workspace};
use gpui_kit::{
    App, Context, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point,
    StatefulInteractiveElement, Window,
    base::{Transition, TransitionState},
};
use std::{collections::BTreeMap, time::Duration};

pub(super) const HOVER_LIFT: f32 = 0.46;

/// A split can leave one tab per page. The strip remembers its selection
/// even when none of the next page's elements were in the previous frame.
#[derive(Default)]
pub(super) struct Lifts {
    selected: Option<TabId>,
    visible: BTreeMap<TabId, TransitionState<f32>>,
    hovered: Option<TabId>,
    pressed: Option<TabId>,
    pub(super) press_origin: Option<(TabId, Point<Pixels>)>,
}

impl Lifts {
    // Hover, press and selection share one transition. A click continues the
    // rise from the current height, including when a quick click interrupts it.
    pub(super) fn track<E: StatefulInteractiveElement>(
        tab: E,
        group: PaneId,
        id: TabId,
        cx: &Context<Workspace>,
    ) -> E {
        let update = move |w: &mut Workspace,
                           hovered: bool,
                           pressed: Option<bool>,
                           cx: &mut Context<Workspace>| {
            let Some(group) = w.groups.get_mut(&group) else {
                return;
            };
            let lifts = group.lifts.get_mut();
            let before = (lifts.hovered, lifts.pressed);
            if hovered {
                lifts.hovered = Some(id);
            } else if lifts.hovered == Some(id) {
                lifts.hovered = None;
            }
            if pressed == Some(true) {
                lifts.pressed = Some(id);
            } else if (!hovered || pressed == Some(false)) && lifts.pressed == Some(id) {
                lifts.pressed = None;
            }
            if before != (lifts.hovered, lifts.pressed) {
                cx.notify();
            }
        };
        tab.on_hover(cx.listener(move |w, over: &bool, _, cx| update(w, *over, None, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, event: &MouseDownEvent, _, cx| {
                    update(w, true, Some(true), cx);
                    if let Some(data) = w.groups.get_mut(&group) {
                        data.lifts.get_mut().press_origin = Some((id, event.position));
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |w, _: &MouseUpEvent, _, cx| update(w, true, Some(false), cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |w, _: &MouseUpEvent, _, cx| update(w, false, Some(false), cx)),
            )
    }

    pub(super) fn sample(
        &mut self,
        order: &[TabId],
        active: TabId,
        incoming: Option<TabId>,
        win: &mut Window,
        cx: &mut App,
    ) -> Vec<f32> {
        let selected = incoming.unwrap_or(active);
        let previous = self.selected.replace(selected);
        self.visible
            .retain(|id, _| Some(*id) != incoming && order.contains(id));
        if cx.has_active_drag() || self.hovered.is_some_and(|id| !order.contains(&id)) {
            self.hovered = None;
            self.pressed = None;
        }
        order
            .iter()
            .map(|&id| {
                if incoming == Some(id) {
                    // Hand off a fully raised preview to the committed tab.
                    return 1.;
                }
                let (target, ms) = if selected == id {
                    (1., 140)
                } else if self.pressed == Some(id) {
                    (0.76, 55)
                } else if self.hovered == Some(id) {
                    (HOVER_LIFT, 95)
                } else {
                    (0., 140)
                };
                let policy = Transition::new(Duration::from_millis(ms));
                let state = self.visible.entry(id).or_insert_with(|| {
                    let state = TransitionState::default();
                    // The first sample is adopted immediately. A newly visible
                    // selection starts at rest, except on initial display or drop.
                    if id == selected && previous.is_some_and(|old| old != id) {
                        state.sample(0., policy.clone(), win, cx);
                    }
                    state
                });
                state.sample(target, policy.clone(), win, cx).value
            })
            .collect()
    }
}
