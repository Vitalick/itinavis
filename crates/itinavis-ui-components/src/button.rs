//! Application surfaces on the public Kit button. Kit owns hit testing,
//! keyboard activation, icons, loading, accessible names and focus rings.
use crate::motion::{Pointer, mix};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, Hsla, InteractiveElement, Interactivity,
    IntoElement, ParentElement, RenderOnce, SharedString, StyleRefinement, Styled, Window, point,
    prelude::FluentBuilder, px,
};
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Selectable, Sizable, Size, StyledExt,
    button::{
        Button as KitButton, ButtonCustomVariant as Palette, ButtonRounded, ButtonVariant,
        ButtonVariants,
    },
};

#[derive(Clone, Copy)]
pub struct ButtonCustomVariant {
    foreground: Hsla,
    hover: Hsla,
    active: Hsla,
}

impl ButtonCustomVariant {
    pub fn new(cx: &App) -> Self {
        let t = cx.theme();
        Self {
            foreground: t.foreground,
            hover: t.button_hover,
            active: t.button_active,
        }
    }
    pub fn foreground(mut self, color: Hsla) -> Self {
        self.foreground = color;
        self
    }
    pub fn hover(mut self, color: Hsla) -> Self {
        self.hover = color;
        self
    }
    pub fn active(mut self, color: Hsla) -> Self {
        self.active = color;
        self
    }
}

type Hover = Box<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    inner: KitButton,
    variant: ButtonVariant,
    colors: Option<ButtonCustomVariant>,
    disabled: bool,
    loading: bool,
    outline: bool,
    on_hover: Option<Hover>,
    tooltip: Option<SharedString>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        Self {
            inner: KitButton::new(id.clone()),
            id,
            variant: ButtonVariant::Default,
            colors: None,
            disabled: false,
            loading: false,
            outline: false,
            on_hover: None,
            tooltip: None,
        }
    }
    pub fn custom(mut self, colors: ButtonCustomVariant) -> Self {
        self.colors = Some(colors);
        self
    }
    pub fn outline(mut self) -> Self {
        self.outline = true;
        self
    }
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self.inner = self.inner.loading(loading);
        self
    }
    pub fn on_hover(mut self, f: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Box::new(f));
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.on_click(f);
        self
    }
    pub fn compact(mut self) -> Self {
        self.inner = self.inner.compact();
        self
    }
    pub fn rounded(mut self, radius: impl Into<ButtonRounded>) -> Self {
        self.inner = self.inner.rounded(radius);
        self
    }
    pub fn label(mut self, value: impl Into<SharedString>) -> Self {
        self.inner = self.inner.label(value);
        self
    }
    pub fn accessibility_label(mut self, value: impl Into<SharedString>) -> Self {
        self.inner = self.inner.accessibility_label(value);
        self
    }
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.inner = self.inner.icon(icon.into());
        self
    }
    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.inner = self.inner.track_focus(focus);
        self
    }
    pub fn tab_stop(mut self, enabled: bool) -> Self {
        self.inner = self.inner.tab_stop(enabled);
        self
    }
    pub fn dropdown_caret(mut self, enabled: bool) -> Self {
        self.inner = self.inner.dropdown_caret(enabled);
        self
    }
    pub fn toggled(mut self, enabled: bool) -> Self {
        self.inner = self.inner.toggled(enabled);
        self
    }
    pub fn aria_expanded(mut self, enabled: bool) -> Self {
        self.inner = self.inner.aria_expanded(enabled);
        self
    }
}

impl gpui::StatefulInteractiveElement for Button {}

impl InteractiveElement for Button {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}
impl ParentElement for Button {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(children);
    }
}
impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}
impl Selectable for Button {
    fn selected(mut self, value: bool) -> Self {
        self.inner = self.inner.selected(value);
        self
    }
    fn is_selected(&self) -> bool {
        self.inner.is_selected()
    }
    fn open(mut self, value: bool) -> Self {
        self.inner = self.inner.open(value);
        self
    }
    fn is_open(&self) -> bool {
        self.inner.is_open()
    }
}
impl Disableable for Button {
    fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self.inner = self.inner.disabled(value);
        self
    }
}
impl Sizable for Button {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.inner = self.inner.with_size(size);
        self
    }
}
impl ButtonVariants for Button {
    fn with_variant(mut self, v: ButtonVariant) -> Self {
        self.variant = v;
        self.colors = None;
        self
    }
}

#[derive(Clone, Copy)]
struct Surface {
    fill: Hsla,
    edge: Hsla,
    ink: Hsla,
}

impl Surface {
    fn blend(self, other: Self, amount: f32) -> Self {
        Self {
            fill: mix(self.fill, other.fill, amount),
            edge: mix(self.edge, other.edge, amount),
            ink: mix(self.ink, other.ink, amount),
        }
    }
    fn emphasize(self, amount: f32) -> Self {
        self.blend(
            Self {
                fill: self.ink,
                edge: self.ink,
                ..self
            },
            amount,
        )
    }
}

impl Button {
    fn surfaces(&mut self, cx: &App) -> [Surface; 3] {
        let t = cx.theme();
        let clear = t.transparent;
        let (fill, edge, ink, hover, down) = if let Some(c) = self.colors {
            (clear, clear, c.foreground, c.hover, c.active)
        } else {
            match self.variant {
                ButtonVariant::Ghost => (
                    clear,
                    clear,
                    t.secondary_foreground,
                    if t.mode.is_dark() {
                        t.accent.opacity(0.5)
                    } else {
                        t.accent
                    },
                    t.button_active,
                ),
                ButtonVariant::Primary => (
                    t.button_primary,
                    clear,
                    t.button_primary_foreground,
                    t.button_primary_hover,
                    t.button_primary_active,
                ),
                ButtonVariant::Danger => (
                    t.button_danger,
                    clear,
                    t.button_danger_foreground,
                    t.button_danger_hover,
                    t.button_danger_active,
                ),
                ButtonVariant::Secondary => (
                    t.button_secondary,
                    clear,
                    t.button_secondary_foreground,
                    t.button_secondary_hover,
                    t.button_secondary_active,
                ),
                ButtonVariant::Success => (
                    t.button_success,
                    clear,
                    t.button_success_foreground,
                    t.button_success_hover,
                    t.button_success_active,
                ),
                ButtonVariant::Info => (
                    t.button_info,
                    clear,
                    t.button_info_foreground,
                    t.button_info_hover,
                    t.button_info_active,
                ),
                ButtonVariant::Warning => (
                    t.button_warning,
                    clear,
                    t.button_warning_foreground,
                    t.button_warning_hover,
                    t.button_warning_active,
                ),
                _ if self.outline => (
                    t.input_background(),
                    t.input,
                    t.button_foreground,
                    t.input.opacity(0.5),
                    t.input.opacity(0.7),
                ),
                _ => (
                    t.button.opacity(0.86),
                    t.border.opacity(0.58),
                    t.foreground.blend(t.muted_foreground.opacity(0.50)),
                    t.button_hover,
                    t.button_active,
                ),
            }
        };
        let ghost = self.colors.is_none() && self.variant.is_ghost();
        let selected = self.is_selected() || self.is_open();
        let default = self.colors.is_none() && self.variant == ButtonVariant::Default;
        let style = self.inner.style();
        let fill = if selected {
            if ghost { t.secondary_active } else { down }
        } else {
            fill
        };
        let rest = Surface {
            fill: style
                .background
                .as_ref()
                .and_then(|b| b.color()?.as_solid())
                .unwrap_or(fill),
            ink: style.text.color.unwrap_or(ink),
            edge: style.border_color.unwrap_or(edge),
        };
        if selected {
            return [rest, rest.emphasize(0.08), rest.emphasize(0.17)];
        }
        let edge = if default { t.input } else { edge };
        [
            rest,
            Surface {
                fill: hover,
                edge,
                ink: if ghost { t.accent_foreground } else { ink },
            },
            Surface {
                fill: down,
                edge,
                ink,
            },
        ]
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_kit(window, cx)
    }
}
impl Button {
    /// Notification actions require the concrete Kit type.
    pub fn into_kit(self, window: &mut Window, cx: &mut App) -> KitButton {
        self.resolve(window, cx).0
    }

    pub(crate) fn resolve(
        mut self,
        window: &mut Window,
        cx: &mut App,
    ) -> (KitButton, Option<Hsla>) {
        // The native tooltip has its own slot. Kit's managed trigger would
        // compete with the hover animation for the same on_hover listener.
        if let Some(text) = self.tooltip.take() {
            self = gpui::StatefulInteractiveElement::aria_description(self, text.clone());
            self.inner.interactivity().tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
            });
        }
        if self.disabled
            || matches!(
                self.variant,
                ButtonVariant::Text | ButtonVariant::Link | ButtonVariant::Custom(_)
            )
        {
            return (
                self.inner
                    .with_variant(self.variant)
                    .when(self.outline, |b| b.outline()),
                None,
            );
        }
        let selected = self.is_selected() || self.is_open();
        let [rest, hover, press] = self.surfaces(cx);
        let (state, [over, down]) = Pointer::attach(self.id, window, cx);
        let frame = if self.loading {
            rest
        } else {
            rest.blend(hover, over).blend(press, down)
        };
        // Resolve Kit's three pointer styles to this frame's colours so its
        // immediate hover style cannot replace an in-progress transition.
        let colors = Palette::new(cx)
            .color(frame.edge)
            .foreground(frame.ink)
            .hover(frame.fill)
            .active(frame.fill);
        let normal = self.variant == ButtonVariant::Default && self.colors.is_none();
        if normal || self.outline {
            let style = self.inner.style().clone();
            self.inner = self.inner.border_1().refine_style(&style);
        }
        let mut inner = self
            .inner
            .custom(colors)
            .when(normal && !self.outline, |b| {
                b.shadow(vec![gpui::BoxShadow {
                    inset: false,
                    color: Hsla::black().opacity(0.09),
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(3.),
                    spread_radius: px(0.),
                }])
            })
            .bg(frame.fill)
            .border_color(frame.edge)
            .text_color(frame.ink);
        if !self.loading {
            inner = Pointer::press(inner, state.clone(), cx).on_hover(move |over, win, cx| {
                Pointer::change(&state, Some(*over), (!*over).then_some(false), cx);
                if let Some(callback) = &self.on_hover {
                    callback(over, win, cx);
                }
            });
        }
        let highlighted = selected || (!self.loading && (over > 0. || down > 0.));
        (
            inner,
            (highlighted && (normal || self.outline)).then_some(frame.edge),
        )
    }
}
