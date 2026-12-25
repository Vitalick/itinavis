use crate::{Button, control};
use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, StyleRefinement,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_kit::{
    base::LogicalStyledExt,
    component::{
        ActiveTheme, Disableable, Selectable, Sizable, Size, StyledExt,
        button::{ButtonVariant, ButtonVariants},
    },
};

/// A joined horizontal set of individually actionable buttons.
#[derive(IntoElement)]
pub struct ButtonGroup {
    id: ElementId,
    buttons: Vec<Button>,
    style: StyleRefinement,
    size: Option<Size>,
    variant: Option<ButtonVariant>,
    disabled: bool,
    compact: bool,
}
impl ButtonGroup {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            buttons: vec![],
            style: StyleRefinement::default(),
            size: None,
            variant: None,
            disabled: false,
            compact: false,
        }
    }
    pub fn child(mut self, button: Button) -> Self {
        self.buttons.push(button);
        self
    }
    pub fn children(mut self, buttons: impl IntoIterator<Item = Button>) -> Self {
        self.buttons.extend(buttons);
        self
    }
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
}
impl Disableable for ButtonGroup {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}
impl Sizable for ButtonGroup {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = Some(size.into());
        self
    }
}
impl ButtonVariants for ButtonGroup {
    fn with_variant(mut self, v: ButtonVariant) -> Self {
        self.variant = Some(v);
        self
    }
}
impl Styled for ButtonGroup {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[derive(IntoElement)]
struct JoinedButton(Button);

impl RenderOnce for JoinedButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (button, edge) = self.0.resolve(window, cx);
        // The left neighbour owns the single divider. Repaint it in the
        // active colour without moving the label or resizing the hit box.
        div()
            .relative()
            .flex()
            .min_w_0()
            .child(button)
            .when_some(edge, |d, color| {
                d.child(
                    div()
                        .absolute()
                        .left(px(-1.))
                        .top_0()
                        .bottom_0()
                        .w(px(1.))
                        .bg(color),
                )
            })
    }
}
impl RenderOnce for ButtonGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let n = self.buttons.len();
        // A single shadow keeps the dividers between adjacent buttons clean.
        let raised = n > 0
            && !self.disabled
            && self.variant.is_none_or(|v| v == ButtonVariant::Default)
            && self.buttons.iter().all(Button::standard);
        let rtl = gpui_kit::base::LayoutDirection::global(cx).is_rtl();
        // A column may stretch the outer row. Keep the shadow on the
        // content-sized strip so it stops at the last button.
        let buttons = div()
            .flex()
            .flex_row_dir(cx)
            .items_center()
            .when(raised, |group| {
                control::raised(group.rounded(cx.theme().radius))
            })
            .children(self.buttons.into_iter().enumerate().map(|(i, b)| {
                let selected = b.is_selected();
                let position = if rtl { n - 1 - i } else { i };
                let button = b
                    .toggled(selected)
                    .when_some(self.size, |b, size| b.with_size(size))
                    .when_some(self.variant, |b, v| b.with_variant(v))
                    .when(self.disabled, |b| b.disabled(true))
                    .when(self.compact, |b| b.compact())
                    .when(raised, Button::joined)
                    .when(position + 1 < n, |b| b.rounded_r_none());
                if position > 0 {
                    JoinedButton(button.rounded_l_none().border_l_0()).into_any_element()
                } else {
                    button.into_any_element()
                }
            }));
        div()
            .id(self.id)
            .flex()
            .flex_row_dir(cx)
            .items_center()
            .refine_style(&self.style)
            .child(buttons)
    }
}
