//! Tab surfaces share the workspace texture. The strip owns all their shadows.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct TabFace {
    pub width: Pixels,
    pub slot_width: Option<Pixels>,
    pub compact: bool,
    pub dx: Pixels,
    pub preview: bool,
    pub vacated: bool,
    pub marked: bool,
    pub selected: bool,
    pub focused: bool,
    pub lift: f32,
}

pub(super) fn layer(
    geometry: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    clip: Rc<Cell<Option<Bounds<Pixels>>>>,
    lifts: Vec<Option<f32>>,
    bottom: bool,
    aura: Option<Arc<RenderImage>>,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |strip, _, win, cx| {
            let children = geometry.borrow();
            let tabs = children
                .iter()
                .skip(2)
                .copied()
                .zip(lifts.iter().copied())
                .filter_map(|(bounds, lift)| Some((bounds, lift?)));
            let corners = Corners {
                top_left: if bottom { px(0.) } else { px(10.) },
                top_right: if bottom { px(0.) } else { px(10.) },
                bottom_left: if bottom { px(10.) } else { px(0.) },
                bottom_right: if bottom { px(10.) } else { px(0.) },
            };
            let theme = cx.theme();
            let recessed = theme
                .background
                .blend(theme.tab_bar.opacity(0.76))
                .blend(theme.tab.opacity(0.87));
            let depth = if theme.is_dark() { 0.32 } else { 0.14 };
            let shadow = |opacity, blur| BoxShadow {
                inset: false,
                color: Hsla::black().opacity(opacity),
                offset: Point::default(),
                blur_radius: px(blur),
                spread_radius: px(0.),
            };

            // Paint recessed faces first. The sheet casts a shadow back onto
            // them. Clipping here also protects content during a tab switch.
            win.with_content_mask(
                Some(ContentMask {
                    bounds: clip.get().unwrap_or(strip),
                }),
                |win| {
                    for (bounds, lift) in tabs.clone() {
                        if lift == 0. {
                            win.paint_quad(
                                fill(bounds, theme.tab.opacity(0.87)).corner_radii(corners),
                            );
                        }
                    }
                    let mut sheet = strip;
                    sheet.origin.y += if bottom {
                        -strip.size.height
                    } else {
                        strip.size.height
                    };
                    win.paint_drop_shadows(sheet, Corners::default(), &[shadow(depth, 5.)]);
                    for (bounds, lift) in tabs.clone() {
                        if lift > 0. {
                            win.paint_drop_shadows(bounds, corners, &[shadow(depth * lift, 8.)]);
                        }
                    }

                    // Reuse the same atlas entry and window coordinates as the
                    // pane, including when a split moves or loses keyboard focus.
                    let viewport = Bounds::new(Point::default(), win.viewport_size());
                    for (bounds, lift) in tabs {
                        if lift <= 0. {
                            continue;
                        }
                        // Same undercoat as the root, including the first frame
                        // before the texture is ready.
                        win.paint_quad(fill(bounds, theme.background).corner_radii(corners));
                        if let Some(image) = &aura {
                            let _ =
                                win.paint_image(bounds, viewport, corners, image.clone(), 0, false);
                        }
                        if lift < 1. {
                            win.paint_quad(
                                fill(bounds, recessed.opacity(1. - lift)).corner_radii(corners),
                            );
                        }
                    }
                },
            );
        },
    )
    .absolute()
    .inset_0()
}
