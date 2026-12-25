//! Small optical sizes for the bundled icons. Separate paths keep the two
//! rasterizations independent in GPUI's SVG cache when a window changes DPI.
use gpui_kit::{
    App, AssetSource, Global, SharedString, Window, assets::AllAssets, component::set_icon_resolver,
};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashMap,
};

pub(crate) struct Icons;

const SMALL: &str = "small/";

#[derive(Default)]
struct IconScale {
    small: Cell<bool>,
    paths: RefCell<HashMap<String, SharedString>>,
}

impl Global for IconScale {}

pub(crate) fn init(cx: &mut App) {
    cx.set_global(IconScale::default());
    set_icon_resolver(cx, |path, cx| {
        let scale = cx.global::<IconScale>();
        if !scale.small.get() || !path.starts_with("icons/") || !path.ends_with(".svg") {
            return None;
        }
        let mut paths = scale.paths.borrow_mut();
        if let Some(name) = paths.get(path) {
            return Some(name.clone());
        }
        let name = SharedString::from(format!("{SMALL}{path}"));
        paths.insert(path.to_owned(), name.clone());
        Some(name)
    });
}

// Kit resolves icon names synchronously as it lays out the current window.
// Sample that window on each render, including background windows.
pub(crate) fn use_window_scale(window: &Window, cx: &App) {
    if let Some(scale) = cx.try_global::<IconScale>() {
        scale.small.set(use_small_icons(window.scale_factor()));
    }
}

fn use_small_icons(scale: f32) -> bool {
    // At 150% the smallest (12 DIP) button icon has 18 physical pixels.
    scale < 1.5
}

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        let Some(name) = path.strip_prefix(SMALL) else {
            return AllAssets.load(path);
        };
        Ok(AllAssets
            .load(name)?
            .map(|original| small_svg(name, original)))
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        AllAssets.list(path)
    }
}

fn small_svg(name: &str, original: Cow<'static, [u8]>) -> Cow<'static, [u8]> {
    // Pixel-aligned edges and wider gaps for the three adjacent server
    // actions and the terminal tab indicators.
    let drawing = match name {
        "icons/terminal.svg" => {
            r#"<path d="M1 2l4 4-4 4M6 10h5" fill="none" stroke="black" stroke-width="1.5"/>"#
        }
        "icons/rows-2.svg" => {
            r#"<path fill-rule="evenodd" d="M1 1h10v10H1zM2 2v3h8V2zM2 7v3h8V7z"/>"#
        }
        "icons/folder-open.svg" => {
            r#"<path fill-rule="evenodd" d="M0 1h5l2 2h4v2h1l-2 6H0zM1 2v6l1-3h8V4H6L4 2zM3 6l-1.4 4h7.6l1.4-4z"/>"#
        }
        "icons/square-terminal.svg" => {
            r#"<path fill-rule="evenodd" d="M0 1h12v10H0zM1 2v8h10V2z"/><path d="M3 4l2 2-2 2M6 8h3" stroke="black" fill="none" stroke-width="1.25"/>"#
        }
        "icons/square-play.svg" => {
            r#"<path fill-rule="evenodd" d="M1 1h10v10H1zM2 2v8h8V2z"/><path d="M4.5 3.5v5L8.5 6z"/>"#
        }
        "icons/keyboard.svg" => {
            r#"<path fill-rule="evenodd" d="M0 1h12v10H0zM1 2v8h10V2zM2 4h2v1H2zM5 4h2v1H5zM8 4h2v1H8zM3 7h6v1H3z"/>"#
        }
        _ => {
            // Keep the 24-unit viewBox, give fine strokes a little more
            // coverage and avoid shrinking rounded corners into grey dots.
            let Ok(svg) = std::str::from_utf8(&original) else {
                return original;
            };
            let mut svg = svg
                .replacen("width=\"24", "width=\"12", 1)
                .replacen("height=\"24", "height=\"12", 1)
                .replacen("stroke-width=\"2\"", "stroke-width=\"2.5\"", 1)
                .replace("rx=\"2\"", "rx=\"1\"")
                .replace("ry=\"2\"", "ry=\"1\"");
            if !svg.contains("width=") {
                svg = svg.replacen("<svg ", "<svg width=\"12\" height=\"12\" ", 1);
            }
            return Cow::Owned(svg.into_bytes());
        }
    };
    Cow::Owned(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12">{drawing}</svg>"#).into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{
        AppContext, Context, IntoElement, Render, TestAppContext,
        component::{Selectable, Sizable},
        px,
        test::TestWindowExt,
    };
    use gpui_kit::{DevicePixels, SvgRenderer, SvgSize, size};
    use itinavis_ui_components::{Button, ButtonGroup};

    struct Group(&'static str);

    impl Render for Group {
        fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            use_window_scale(win, cx);
            ButtonGroup::new("trio")
                .xsmall()
                .children(["left", "middle", "right"].map(|name| {
                    Button::new(name)
                        .label(name)
                        .selected(name == self.0)
                        .on_click(cx.listener(move |group, _, _, cx| {
                            group.0 = name;
                            cx.notify();
                        }))
                }))
        }
    }

    #[gpui_kit::test]
    async fn grouped_buttons_repaint_the_join_without_moving(cx: &mut TestAppContext) {
        let (window, _) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                init(cx);
                cx.set_reduce_motion(true);
                gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| Group("left")))
            })
            .await
            .unwrap();
        cx.simulate_window_resize(window, size(px(500.), px(90.)));
        cx.update_window(window, |_, win, cx| {
            use gpui_kit::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
            for scale in [1., 1.25, 1.5, 2., 1.] {
                win.set_scale_factor(scale);
                win.render_frame(cx);
                assert_eq!(cx.global::<IconScale>().small.get(), scale < 1.5);
                let expected = ["left", "middle", "right"].map(|id| win.find(id).bounds());
                for id in ["middle", "right"] {
                    let bounds = win.find(id).bounds();
                    win.simulate_mouse_move(bounds.center(), cx);
                    win.render_frame(cx);
                    win.render_frame(cx);
                    let check = |win: &Window| {
                        let rect = bounds.scale(scale);
                        // The renderer snaps edges to physical pixels. A single
                        // DIP divider can therefore occupy one or two pixels.
                        let has_divider = win.painted_quads().iter().any(|q| {
                            (q.bounds.right().0 - rect.left().0).abs() < 1.
                                && q.bounds.size.width.0 <= scale.ceil()
                                && (q.bounds.top().0 - rect.top().0).abs() < 1.
                                && (q.bounds.bottom().0 - rect.bottom().0).abs() < 1.
                                && q.background.as_solid().is_some_and(|c| c.a > 0.)
                        });
                        assert!(has_divider, "missing divider for {id} at {scale}");
                        assert_eq!(
                            expected,
                            ["left", "middle", "right"].map(|id| win.find(id).bounds())
                        );
                    };
                    check(win);
                    let position = bounds.center();
                    let button = MouseButton::Left;
                    win.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            position,
                            button,
                            click_count: 1,
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.render_frame(cx);
                    check(win);
                    win.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            position,
                            button,
                            click_count: 1,
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.simulate_mouse_move(gpui_kit::point(px(450.), px(75.)), cx);
                    win.render_frame(cx);
                    win.render_frame(cx);
                    check(win);
                }
            }
        })
        .unwrap();
    }

    #[test]
    fn small_icons_follow_display_density() {
        for (scale, small) in [(1., true), (1.25, true), (1.5, false), (2., false)] {
            assert_eq!(use_small_icons(scale), small);
        }
    }

    #[test]
    fn both_icon_sets_cover_the_entire_catalog() {
        let renderer = SvgRenderer::new(std::sync::Arc::new(Icons));
        let paths = Icons.list("icons/").unwrap();
        assert!(!paths.is_empty());
        for path in paths {
            let full = AllAssets.load(&path).unwrap().unwrap();
            assert_eq!(Icons.load(&path).unwrap().unwrap(), full);
            let small = Icons.load(&format!("{SMALL}{path}")).unwrap().unwrap();
            assert!(small != full, "{path}");
            let parsed = renderer
                .parse_svg(&small)
                .unwrap_or_else(|e| panic!("{path}: {e}"));
            let pixels = size(DevicePixels(12), DevicePixels(12));
            let image = renderer
                .render_parsed(&parsed, SvgSize::Size(pixels))
                .unwrap();
            assert_eq!(image.size(0), pixels, "{path}");
            assert!(
                image
                    .as_bytes(0)
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] > 0),
                "{path}"
            );
        }
    }
}
