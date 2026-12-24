//! Overlay controls for horizontal tab and drive strips.
use gpui_kit::{
    component::{
        ActiveTheme,
        scroll::{Scrollbar, ScrollbarHandle, ScrollbarMode},
    },
    prelude::FluentBuilder,
    *,
};

pub fn scroll_strip(handle: &impl ScrollbarHandle, event: &ScrollEvent, win: &Window) -> bool {
    let overflow = handle.content_size().width - handle.viewport_bounds().size.width;
    if overflow <= px(0.) {
        return false;
    }
    let delta = event.delta.pixel_delta(win.rem_size() * 2.);
    let distance = if delta.x.abs() > delta.y.abs() {
        delta.x
    } else {
        delta.y
    };
    handle.set_offset(point(
        (handle.offset().x + distance).clamp(-overflow, px(0.)),
        px(0.),
    ));
    true
}

pub fn strip_scrollbar(
    id: impl Into<ElementId>,
    handle: &(impl ScrollbarHandle + Clone),
    bottom: bool,
    hovered: bool,
) -> AnyElement {
    let thickness = px(8.);
    let mode = if hovered {
        ScrollbarMode::Always
    } else {
        ScrollbarMode::Hover
    };
    div()
        .id(id)
        .test_support()
        .absolute()
        .left_0()
        .when(bottom, |d| d.bottom_0())
        .when(!bottom, |d| d.top_0())
        .w_full()
        .h(thickness)
        .child(
            Scrollbar::horizontal(handle)
                .viewport_from_layout()
                .id("strip-thumb")
                .mode(mode)
                .styles(move |s| {
                    s.track(|t| t.width(thickness))
                        .thumb(|t| t.width(px(3.)).inset(px(1.)))
                        .thumb_hover(|t| t.width(px(6.)))
                        .thumb_active(|t| t.width(px(6.)))
                }),
        )
        .into_any_element()
}

pub fn strip_shadows(handle: impl ScrollbarHandle) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, win, cx| {
            let offset = -handle.offset().x;
            let overflow = handle.content_size().width - handle.viewport_bounds().size.width;
            let shadow = BoxShadow {
                inset: false,
                color: Hsla::black().opacity(if cx.theme().is_dark() { 0.38 } else { 0.18 }),
                offset: Point::default(),
                blur_radius: win.rem_size() * 0.6,
                spread_radius: px(0.),
            };
            win.with_content_mask(Some(ContentMask { bounds }), |win| {
                for (hidden, side) in [(offset, -1.), (overflow - offset, 1.)] {
                    if hidden > px(0.) {
                        let mut edge = bounds;
                        edge.origin.x += bounds.size.width * side;
                        win.paint_drop_shadows(
                            edge,
                            Corners::default(),
                            std::slice::from_ref(&shadow),
                        );
                    }
                }
            });
        },
    )
    .absolute()
    .inset_0()
}
