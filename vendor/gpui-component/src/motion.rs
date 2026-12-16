//! Pointer and popup transitions added for Itinavis.
use gpui::{
    Animation, App, Element, ElementId, Entity, Hsla, InteractiveElement, IntoElement,
    MouseButton, ParentElement, RenderOnce, Rgba, StatefulInteractiveElement, Styled, Window,
};
use std::time::{Duration, Instant};

pub(crate) fn opening() -> Animation {
    Animation::new(Duration::from_millis(110)).with_easing(|t| 1. - (1. - t).powi(3))
}

// Retarget from the currently displayed colour, including on a rapid reversal.
// The second channel paints the press over the hover colour.
#[derive(Default, Clone, Copy)]
pub(crate) struct Pointer {
    from: [f32; 2],
    to: [f32; 2],
    start: Option<Instant>,
}

impl Pointer {
    fn sample(&self, now: Instant) -> ([f32; 2], bool) {
        let Some(start) = self.start else {
            return (self.to, false);
        };
        let duration = if self.to[1] > 0. { 0.055 } else { 0.095 };
        let remaining =
            (1. - now.saturating_duration_since(start).as_secs_f32() / duration).max(0.);
        (
            std::array::from_fn(|i| self.to[i] + (self.from[i] - self.to[i]) * remaining.powi(2)),
            remaining > 0.,
        )
    }

    // A menu already tracks the highlighted row for keyboard navigation.
    pub(crate) fn highlight(
        id: ElementId,
        selected: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> f32 {
        let target = selected as u8 as f32;
        if cx.reduce_motion() {
            return target;
        }
        let state = window.use_keyed_state(id, cx, |_, _| std::cell::Cell::new(Self::default()));
        let mut motion = state.read(cx).get();
        let now = cx.background_executor().now();
        let (current, running) = motion.sample(now);
        if motion.to[0] != target {
            motion.from = current;
            motion.to[0] = target;
            motion.start = Some(now);
            state.read(cx).set(motion);
            window.request_animation_frame();
        } else if running {
            window.request_animation_frame();
        }
        current[0]
    }

    pub(crate) fn attach(
        id: ElementId,
        window: &mut Window,
        cx: &mut App,
    ) -> (Entity<Self>, [f32; 2]) {
        let state = window.use_keyed_state(id, cx, |_, _| Self::default());
        let (weights, running) = state.read(cx).sample(cx.background_executor().now());
        if running {
            window.request_animation_frame();
        }
        (state, weights)
    }

    pub(crate) fn press<E: InteractiveElement>(base: E, state: Entity<Self>, cx: &App) -> E {
        let pressed = state.read(cx).to[1] > 0.;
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
            let [h, p] = motion.to;
            let target = [
                hover.map_or(h, |v| v as u8 as f32),
                press.map_or(p, |v| v as u8 as f32),
            ];
            if target != motion.to {
                let now = cx.background_executor().now();
                motion.from = motion.sample(now).0;
                motion.to = target;
                motion.start = Some(now);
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
    pub(crate) fn pressed_color(mut self, color: Hsla) -> Self {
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

pub(crate) fn caption<E: Element + StatefulInteractiveElement + Styled + ParentElement>(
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
