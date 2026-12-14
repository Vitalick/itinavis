//! Itinavis indicators over the toolkit's keyboard and accessibility controls.
use super::*;
use gpui_kit::{base, component::Icon};
use std::rc::Rc;

type Change<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

fn indicator(checked: bool, radio: bool, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .size(rems(1.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(if checked {
            t.primary
        } else {
            t.muted_foreground
        })
        .bg(if checked && !radio {
            t.primary
        } else {
            t.background
        })
        .when(radio, |d| {
            d.rounded_full().when(checked, |d| {
                d.child(div().size(rems(0.5)).rounded_full().bg(t.primary))
            })
        })
        .when(!radio, |d| {
            d.rounded_sm().when(checked, |d| {
                d.child(
                    Icon::new(IconName::Check)
                        .size(rems(0.8))
                        .text_color(t.primary_foreground),
                )
            })
        })
}

#[derive(IntoElement)]
pub(crate) struct Checkbox {
    id: ElementId,
    name: SharedString,
    accessibility_label: Option<SharedString>,
    checked: bool,
    mixed: bool,
    disabled: bool,
    change: Option<Change<bool>>,
}

impl Checkbox {
    pub(crate) fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            name: SharedString::default(),
            accessibility_label: None,
            checked: false,
            mixed: false,
            disabled: false,
            change: None,
        }
    }
    pub(crate) fn label(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }
    pub(crate) fn accessibility_label(mut self, name: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(name.into());
        self
    }
    pub(crate) fn mixed(mut self, value: bool) -> Self {
        self.mixed = value;
        self
    }
    pub(crate) fn checked(mut self, value: bool) -> Self {
        self.checked = value;
        self
    }
    pub(crate) fn on_change(mut self, cb: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(Rc::new(cb));
        self
    }
}

impl Disableable for Checkbox {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = win
            .use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        base::Checkbox::new(self.id)
            .state(if self.mixed {
                base::CheckboxState::Indeterminate
            } else if self.checked {
                base::CheckboxState::Checked
            } else {
                base::CheckboxState::Unchecked
            })
            .accessibility_label(
                self.accessibility_label
                    .unwrap_or_else(|| self.name.clone()),
            )
            .track_focus(&focus)
            .tab_stop(true)
            .disabled(self.disabled)
            .when_some(self.change, |c, cb| {
                c.on_change(move |state, _, win, cx| {
                    cb(&(state == base::CheckboxState::Checked), win, cx);
                })
            })
            .flex()
            .items_center()
            .gap_2()
            .min_h(rems(1.35))
            .text_sm()
            .when(self.disabled, |c| c.opacity(0.55))
            .when(focus.is_focused(win), |c| {
                c.rounded_sm().bg(cx.theme().accent)
            })
            .child(if self.mixed {
                indicator(false, false, cx)
                    .border_color(cx.theme().primary)
                    .child(div().w(rems(0.55)).h(px(2.)).bg(cx.theme().primary))
            } else {
                indicator(self.checked, false, cx)
            })
            .child(self.name)
    }
}

pub(crate) struct Radio {
    id: ElementId,
    name: SharedString,
}
impl Radio {
    pub(crate) fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            name: SharedString::default(),
        }
    }
    pub(crate) fn label(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }
}

#[derive(IntoElement)]
pub(crate) struct RadioGroup {
    id: ElementId,
    axis: Axis,
    entries: Vec<Radio>,
    selected: Option<usize>,
    change: Option<Change<usize>>,
}
impl RadioGroup {
    pub(crate) fn horizontal(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            axis: Axis::Horizontal,
            entries: Vec::new(),
            selected: None,
            change: None,
        }
    }
    pub(crate) fn vertical(id: impl Into<ElementId>) -> Self {
        Self {
            axis: Axis::Vertical,
            ..Self::horizontal(id)
        }
    }
    pub(crate) fn selected_index(mut self, selected: Option<usize>) -> Self {
        self.selected = selected;
        self
    }
    pub(crate) fn children(mut self, entries: impl IntoIterator<Item = Radio>) -> Self {
        self.entries.extend(entries);
        self
    }
    pub(crate) fn on_change(
        mut self,
        cb: impl Fn(&usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.change = Some(Rc::new(cb));
        self
    }
}
impl RenderOnce for RadioGroup {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.entries.len();
        let items = self.entries.into_iter().enumerate().map(|(i, item)| {
            let checked = self.selected == Some(i);
            let focus = win
                .use_keyed_state(item.id.clone(), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone();
            base::Radio::new(item.id)
                .set_position(i + 1, count)
                .checked(checked)
                .accessibility_label(item.name.clone())
                .track_focus(&focus)
                .tab_stop(true)
                .when_some(self.change.clone(), |r, cb| {
                    r.on_change(move |_, _, win, cx| cb(&i, win, cx))
                })
                .flex()
                .gap_2()
                .min_h(rems(1.35))
                .items_center()
                .text_sm()
                .when(focus.is_focused(win), |c| {
                    c.rounded_sm().bg(cx.theme().accent)
                })
                .child(indicator(checked, true, cx))
                .child(item.name)
        });
        base::RadioGroup::new(self.id).axis(self.axis).child(
            div()
                .flex()
                .gap_2()
                .items_start()
                .when(self.axis == Axis::Vertical, |d| d.flex_col())
                .when(self.axis == Axis::Horizontal, |d| d.flex_wrap().gap_x_3())
                .children(items),
        )
    }
}
