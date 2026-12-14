use super::TabId;
use gpui_kit::{
    App, Window,
    base::{Transition, TransitionState},
};
use std::{collections::BTreeMap, time::Duration};

/// A split can leave one tab per page. The strip remembers its selection
/// even when none of the next page's elements were in the previous frame.
#[derive(Default)]
pub(super) struct Lifts {
    selected: Option<TabId>,
    visible: BTreeMap<TabId, TransitionState<f32>>,
}

impl Lifts {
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
        let policy = Transition::new(Duration::from_millis(140));
        order
            .iter()
            .map(|&id| {
                if incoming == Some(id) {
                    // Hand off a fully raised preview to the committed tab.
                    return 1.;
                }
                let state = self.visible.entry(id).or_insert_with(|| {
                    let state = TransitionState::default();
                    // The first sample is adopted immediately. A newly visible
                    // selection starts at rest, except on initial display or drop.
                    if id == selected && previous.is_some_and(|old| old != id) {
                        state.sample(0., policy.clone(), win, cx);
                    }
                    state
                });
                let target = if selected == id { 1. } else { 0. };
                state.sample(target, policy.clone(), win, cx).value
            })
            .collect()
    }
}
