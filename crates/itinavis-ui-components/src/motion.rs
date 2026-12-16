//! Pointer and popup transitions shared by Itinavis surfaces.
use gpui::{
    Animation, App, Element, ElementId, Entity, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, RenderOnce, Rgba, StatefulInteractiveElement, Styled, Window,
};
use gpui_kit::base::motion::{Transition, transition};
use std::time::Duration;

pub fn opening() -> Animation {
    Animation::new(Duration::from_millis(110)).with_easing(|t| 1. - (1. - t).powi(3))
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Pointer {
    hovered: bool,
    pressed: bool,
}

impl Pointer {
    pub(crate) fn attach(
        id: ElementId,
        window: &mut Window,
        cx: &mut App,
    ) -> (Entity<Self>, [f32; 2]) {
        let state = window.use_keyed_state(id.clone(), cx, |_, _| Self::default());
        let target = *state.read(cx);
        let policy = Transition::new(Duration::from_millis(if target.pressed { 55 } else { 95 }))
            .ease(|t| 1. - (1. - t).powi(2));
        let hover = transition(
            (id.clone(), "hover"),
            f32::from(target.hovered),
            policy.clone(),
            window,
            cx,
        );
        let press = transition((id, "press"), f32::from(target.pressed), policy, window, cx);
        (state, [hover, press])
    }

    pub(crate) fn press<E: InteractiveElement>(base: E, state: Entity<Self>, cx: &App) -> E {
        let pressed = state.read(cx).pressed;
        let down = state.clone();
        let up = state.clone();
        let base = base
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                Pointer::change(&down, Some(true), Some(true), cx)
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                Pointer::change(&up, None, Some(false), cx)
            });
        if pressed {
            base.on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                Pointer::change(&state, Some(false), Some(false), cx)
            })
        } else {
            base
        }
    }

    pub(crate) fn change(
        state: &Entity<Self>,
        hover: Option<bool>,
        press: Option<bool>,
        cx: &mut App,
    ) {
        state.update(cx, |motion, cx| {
            let next = (
                hover.unwrap_or(motion.hovered),
                press.unwrap_or(motion.pressed),
            );
            if next != (motion.hovered, motion.pressed) {
                (motion.hovered, motion.pressed) = next;
                cx.notify();
            }
        });
    }
}

// Premultiplied components avoid flashing white when a ghost button fades in.
pub(crate) fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    if t <= 0. || a == b {
        return a;
    }
    if t >= 1. {
        return b;
    }
    let (a, b) = (a.to_rgb(), b.to_rgb());
    let (lo, hi) = (a.a * (1. - t), b.a * t);
    let alpha = lo + hi;
    if alpha == 0. {
        return a.into();
    }
    let channel = |x: f32, y: f32| (lo * x + hi * y) / alpha;
    Rgba {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: alpha,
    }
    .into()
}

#[derive(IntoElement)]
pub struct HoverFill<E: Element + StatefulInteractiveElement + Styled + ParentElement> {
    base: E,
    hover: Option<Hsla>,
    active: Option<Hsla>,
    foreground: Option<Hsla>,
    border: Option<Hsla>,
}

impl<E: Element + StatefulInteractiveElement + Styled + ParentElement> HoverFill<E> {
    pub fn pressed_color(mut self, color: Hsla) -> Self {
        self.active = Some(color);
        self
    }
}

/// Animate a custom row without introducing an extra layout or hit-test box.
pub fn hover_fill<E: Element + StatefulInteractiveElement + Styled + ParentElement>(
    base: E,
    hover: Option<Hsla>,
) -> HoverFill<E> {
    HoverFill {
        base,
        hover,
        active: None,
        foreground: None,
        border: None,
    }
}

/// Keep the existing surface (e.g. a tab gradient) while highlighting its edge.
pub fn hover_outline<E: Element + StatefulInteractiveElement + Styled + ParentElement>(
    base: E,
    border: Option<Hsla>,
    foreground: Option<Hsla>,
) -> HoverFill<E> {
    HoverFill {
        base,
        hover: None,
        active: None,
        foreground,
        border,
    }
}

pub fn caption<E: Element + StatefulInteractiveElement + Styled + ParentElement>(
    base: E,
    hover: Hsla,
    active: Hsla,
    foreground: Hsla,
) -> impl IntoElement {
    HoverFill {
        base,
        hover: Some(hover),
        active: Some(active),
        foreground: Some(foreground),
        border: None,
    }
}

impl<E: Element + StatefulInteractiveElement + Styled + ParentElement> ParentElement
    for HoverFill<E>
{
    fn extend(&mut self, children: impl IntoIterator<Item = gpui::AnyElement>) {
        self.base.extend(children)
    }
}
impl<E: Element + StatefulInteractiveElement + Styled + ParentElement> InteractiveElement
    for HoverFill<E>
{
    fn interactivity(&mut self) -> &mut gpui::Interactivity {
        self.base.interactivity()
    }
}
impl<E: Element + StatefulInteractiveElement + Styled + ParentElement> StatefulInteractiveElement
    for HoverFill<E>
{
}
impl<E: Element + StatefulInteractiveElement + Styled + ParentElement> Styled for HoverFill<E> {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.base.style()
    }
}
impl<E: Element + StatefulInteractiveElement + Styled + ParentElement> RenderOnce for HoverFill<E> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut base = self.base;
        if self.hover.is_none() && self.border.is_none() {
            return base;
        }
        let Some(id) = Element::id(&base).filter(|_| !cx.reduce_motion()) else {
            base = base.hover(|s| {
                let s = if let Some(bg) = self.hover {
                    s.bg(bg)
                } else {
                    s
                };
                let s = if let Some(edge) = self.border {
                    s.border_color(edge)
                } else {
                    s
                };
                if let Some(fg) = self.foreground {
                    s.text_color(fg)
                } else {
                    s
                }
            });
            if let Some(active) = self.active {
                base = base.active(|s| s.bg(active));
            }
            return base;
        };
        let (state, [over, press]) = Pointer::attach(id, window, cx);
        if over > 0. || press > 0. {
            if let Some(hover) = self.hover {
                let from = base
                    .style()
                    .background
                    .as_ref()
                    .and_then(|bg| bg.color()?.as_solid())
                    .unwrap_or_else(Hsla::transparent_black);
                let tint = mix(from, hover, over);
                let active = self.active.unwrap_or_else(|| hover.opacity(0.7));
                base = base.bg(mix(tint, active, press));
            }
            if let Some(border) = self.border {
                let from = base
                    .style()
                    .border_color
                    .unwrap_or_else(Hsla::transparent_black);
                base = base.border_color(mix(from, border, over));
            }
            if let Some(fg) = self.foreground {
                let from = base
                    .style()
                    .text
                    .color
                    .unwrap_or_else(|| window.text_style().color);
                base = base.text_color(mix(from, fg, over));
            }
        }
        Pointer::press(base, state.clone(), cx).on_hover(move |hovered, _, cx| {
            Pointer::change(&state, Some(*hovered), (!*hovered).then_some(false), cx);
        })
    }
}
