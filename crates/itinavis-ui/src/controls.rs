//! Itinavis controls built on the toolkit's keyboard and accessibility behavior.
use super::*;
use gpui_kit::{
    base,
    component::{
        Icon, TITLE_BAR_HEIGHT,
        command::{Command, CommandState},
        dialog::Dialog,
    },
};
use std::rc::Rc;

pub(crate) fn count_label(count: u64, forms: [&str; 3]) -> String {
    let form = if gpui_kit::component::locale().starts_with("ru") {
        match (count % 100, count % 10) {
            (11..=14, _) => 2,
            (_, 1) => 0,
            (_, 2..=4) => 1,
            _ => 2,
        }
    } else {
        usize::from(count != 1)
    };
    format!("{count} {}", label(forms[form]))
}

type Change<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

/// Keep the same section boundaries in settings and the standalone profile editor.
pub(crate) fn settings_group(key: &str, compact: bool, cx: &App) -> Div {
    let theme = cx.theme();
    let inset = rems(if compact { 0.5 } else { 0.75 });
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .flex_shrink_0()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.group_box)
        .p(inset)
        .when(!key.is_empty(), |d| {
            d.child(
                div()
                    .mx(-inset)
                    .mt(-inset)
                    .px(inset)
                    .py_1p5()
                    .rounded_t_md()
                    .bg(if theme.is_dark() {
                        theme.muted
                    } else {
                        theme.sidebar
                    })
                    .text_color(theme.foreground)
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label(key)),
            )
        })
}

/// The macOS viewport includes the system window buttons. Measure the
/// available area on every render, including while a dialog is already open.
pub(crate) fn workspace_dialog(
    dialog: Dialog,
    win: &Window,
    cx: &App,
    width_rems: f32,
    height_rems: f32,
) -> Dialog {
    let viewport = win.viewport_size();
    let rem = win.rem_size();
    let dialog = dialog.width((viewport.width - rem * 2.).min(rem * width_rems));
    if !cx.platform_info().is_mac() {
        return dialog
            .centered()
            .h((viewport.height - rem * 2.).min(rem * height_rems));
    }
    let top = TITLE_BAR_HEIGHT + rem / 2.;
    let available = (viewport.height - top - rem).max(px(0.));
    let height = available.min(rem * height_rems);
    dialog
        .margin_top(top + (available - height) / 2.)
        .when(height == available, |dialog| dialog.py_2())
        .h(height)
}

/// Import forms use a fraction of the window as a margin at each end.
pub(crate) fn import_dialog_layout(dialog: Dialog, margin: f32, win: &Window, cx: &App) -> Dialog {
    let height = win.viewport_size().height;
    if cx.platform_info().is_mac() {
        let available = (height - TITLE_BAR_HEIGHT).max(px(0.));
        let inset = (available * margin).max(win.rem_size());
        dialog
            .margin_top(TITLE_BAR_HEIGHT + inset)
            .h((available - inset * 2.).max(px(0.)))
    } else {
        dialog.margin_top(height * margin)
    }
}

/// Keep Command's search model, focus and keyboard handling. Its internal
/// input has no suffix slot, so reserve a fixed gutter for a clear button.
pub(crate) fn filter_command(state: &Entity<CommandState>) -> Command {
    let owner = state.downgrade();
    Command::new(state)
        .relative()
        .pr_6()
        .footer(move |state, win, cx| {
            let owner = owner.clone();
            div()
                .absolute()
                .right_0()
                .top_0()
                .w_6()
                // Continue the divider below the medium search field.
                .h(win.rem_size() * 2. + px(1.))
                .border_b_1()
                .border_color(cx.theme().border)
                .flex()
                .items_center()
                .justify_center()
                .when(!state.query(cx).is_empty() && !state.is_loading(), |d| {
                    d.child(
                        Button::new("clear-command-filter")
                            .icon(IconName::Close)
                            .text()
                            .xsmall()
                            .tab_stop(false)
                            .accessibility_label(label("filter.clear"))
                            .tooltip(label("filter.clear"))
                            .on_click(move |_, win, cx| {
                                cx.stop_propagation();
                                let _ = owner.update(cx, |state, cx| {
                                    state.set_query("", win, cx);
                                    state.focus(win, cx);
                                });
                            }),
                    )
                })
        })
}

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
    list_row: bool,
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
            list_row: false,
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
    /// Keep a full-width hit area, keyboard outline and accessible full label
    /// even when the visible text has to be shortened.
    pub(crate) fn list_row(mut self) -> Self {
        self.list_row = true;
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
            .when(self.list_row, |c| {
                let name = self.name.clone();
                c.w_full()
                    .min_w_0()
                    .px_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(transparent_black())
                    .when(self.checked, |c| c.bg(cx.theme().list_active))
                    .when(!self.checked, |c| c.hover(|c| c.bg(cx.theme().list_hover)))
                    .focus_visible(|c| c.border_color(cx.theme().ring))
                    .tooltip(move |win, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(win, cx)
                    })
            })
            .when(!self.list_row && focus.is_focused(win), |c| {
                c.rounded_sm().bg(cx.theme().accent)
            })
            .child(if self.mixed {
                indicator(false, false, cx)
                    .border_color(cx.theme().primary)
                    .child(div().w(rems(0.55)).h(px(2.)).bg(cx.theme().primary))
            } else {
                indicator(self.checked, false, cx)
            })
            .when(!self.name.is_empty(), |c| {
                if self.list_row {
                    c.child(div().flex_1().min_w_0().truncate().child(self.name))
                } else {
                    c.child(self.name)
                }
            })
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
