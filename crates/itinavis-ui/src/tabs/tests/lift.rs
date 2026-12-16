use super::*;
use crate::settings::{Appearance, TabWidth};
use gpui_kit::{component::ActiveTheme, point, size};
use std::time::Duration;

#[gpui_kit::test]
async fn double_click_centers_the_visible_workspace_divider(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, MouseDownEvent};
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1160.), px(760.)));
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        workspace.update(cx, |w, cx| {
            if w.groups.len() == 1 {
                w.split(itinavis::Axis::Columns, win, cx);
            }
            w.ratios.insert(1, 0.65);
            w.layout_epoch += 1;
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    let seam = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let split = win.find(("workspace-split", 1usize)).bounds();
            let right = win.find(("body", 1usize)).bounds();
            assert!(right.left() > split.center().x + px(40.));
            point(
                win.find(("split-second", 1usize)).bounds().left(),
                split.center().y,
            )
        })
        .unwrap();
    cx.update_window(window, |_, win, cx| {
        win.simulate_mouse_move(seam, cx);
        win.render_frame(cx);
        win.dispatch_event(
            gpui_kit::PlatformInput::MouseDown(MouseDownEvent {
                position: seam,
                button: MouseButton::Left,
                click_count: 2,
                ..Default::default()
            }),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(workspace.read(cx).ratios[&1], 0.5);
        let half = win.find(("workspace-split", 1usize)).bounds().center().x;
        let edge = win.find(("split-second", 1usize)).bounds().left();
        assert!((edge - half).abs() <= px(1.), "{edge:?} vs {half:?}");
    })
    .unwrap();
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Surface {
    height: f32,
    lightness: f32,
}

fn painted_tabs(win: &Window, cx: &App, bottom: bool) -> [Surface; 2] {
    let scale = win.scale_factor();
    let body = win.find(("body", 0usize)).bounds().scale(scale);
    let strip = win.find(("strip", 0usize)).bounds().scale(scale);
    let seam = if bottom {
        assert_eq!(strip.top(), body.bottom());
        body.bottom()
    } else {
        assert_eq!(strip.bottom(), body.top());
        body.top()
    };
    let quads = win.painted_quads();
    let rail = quads
        .iter()
        .find(|q| q.bounds == strip && q.background.as_solid().is_some_and(|c| c.a > 0.))
        .expect("painted strip")
        .background
        .as_solid()
        .unwrap();
    let base = cx.theme().background.blend(rail);
    [0usize, 1].map(|id| {
        let tab = win.find(("tab", id)).bounds().scale(scale);
        let layers = quads.iter().filter_map(|q| {
            let fill = q.background.as_solid()?;
            (fill.a > 0.
                    // GPUI splits a rounded fill into disjoint clip masks.
                    && q.content_mask.bounds.contains(&tab.center())
                    && q.bounds.contains(&tab.center())
                    && (q.bounds.size.width - tab.size.width).as_f32().abs() <= 1.)
                .then_some((q.bounds, fill))
        });
        let (paint, _) = layers.clone().next().expect("painted tab surface");
        let surface = layers.fold(base, |color, (_, fill)| color.blend(fill));
        let edge = if bottom { paint.top() } else { paint.bottom() };
        assert_eq!(
            edge, seam,
            "tab {id} detached from the pane, bottom={bottom}"
        );
        Surface {
            height: paint.size.height.as_f32(),
            lightness: surface.l,
        }
    })
}

#[gpui_kit::test]
async fn tab_lift_animates_both_surfaces_at_the_pane_edge_and_respects_reduced_motion(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1200.), px(720.)));
    cx.simulate_window_scale_factor_change(window, 2.);
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        cx.set_reduce_motion(true);
        workspace.update(cx, |w, cx| {
            w.settings.show_tabs = true;
            w.settings.tab_bar.width = TabWidth::Equal;
            // Make the bottom edge of the file pane directly touch the strip.
            w.settings.command = false;
            w.create_tab(0, None, win, cx);
            w.select_tab(0, win, cx);
        });
        win.simulate_mouse_move(point(px(1.), px(1.)), cx);
    })
    .unwrap();
    cx.run_until_parked();

    for mode in [Appearance::Dark, Appearance::Light] {
        for bottom in [false, true] {
            cx.update_window(window, |_, win, cx| {
                mode.apply(win, cx);
                workspace.update(cx, |w, cx| {
                    w.settings.tab_bar.bottom = bottom;
                    w.select_tab(0, win, cx);
                });
                win.render_frame(cx);
                assert_eq!(cx.theme().is_dark(), mode == Appearance::Dark);
            })
            .unwrap();
            let frame = |cx: &mut TestAppContext, ms: u64, change: bool| {
                cx.background_executor
                    .advance_clock(Duration::from_millis(ms));
                cx.update_window(window, |_, win, cx| {
                    if change {
                        let before = workspace.read(cx).active;
                        win.press("ctrl-tab", cx);
                        assert_ne!(workspace.read(cx).active, before);
                    }
                    win.render_frame(cx);
                    painted_tabs(win, cx, bottom)
                })
                .unwrap()
            };
            let baseline = frame(cx, 0, false);
            let [raised, rest] = baseline;
            assert!(
                raised.height > rest.height && raised.lightness > rest.lightness,
                "{baseline:?}"
            );
            cx.update(|cx| cx.set_reduce_motion(false));
            for (from, to) in [(0, 1), (1, 0)] {
                let start = frame(cx, 0, true);
                let moving = frame(cx, 42, false);
                let middle = frame(cx, 28, false);
                let end = frame(cx, 70, false);
                assert_eq!([start[from], start[to]], [raised, rest]);
                assert_eq!([end[from], end[to]], [rest, raised]);
                for id in [from, to] {
                    // Cubic ease-out can round the midpoint to the last
                    // pixel. Check a strictly intermediate height earlier too.
                    assert!(
                        rest.height < moving[id].height && moving[id].height < raised.height,
                        "{moving:?}"
                    );
                    assert!(
                        rest.lightness < middle[id].lightness
                            && middle[id].lightness < raised.lightness,
                        "rest={rest:?}, mid={middle:?}, raised={raised:?}"
                    );
                }
                assert!(
                    middle[to].height >= moving[to].height
                        && middle[from].height <= moving[from].height
                );
                assert!(
                    middle[to].lightness > moving[to].lightness
                        && middle[from].lightness < moving[from].lightness
                );
            }
            let _ = frame(cx, 0, true);
            let interrupted = frame(cx, 42, false);
            let reversed = frame(cx, 0, true);
            for id in [0, 1] {
                assert_eq!(interrupted[id].height, reversed[id].height);
                assert!((interrupted[id].lightness - reversed[id].lightness).abs() < 0.002);
            }
            assert_eq!(frame(cx, 150, false), baseline);
            // Hover and press bring the sheet closer without switching tabs.
            // Committing the selection continues from the held surface.
            let position = cx
                .update_window(window, |_, win, cx| {
                    win.hover(("tab", 1usize), cx);
                    win.render_frame(cx);
                    assert_eq!(painted_tabs(win, cx, bottom), baseline);
                    win.find(("tab", 1usize)).bounds().center()
                })
                .unwrap();
            let hovering = frame(cx, 30, false)[1];
            let hovered = frame(cx, 80, false)[1];
            assert!(rest.lightness < hovering.lightness && hovering.lightness < hovered.lightness);
            assert!(rest.height < hovered.height && hovered.height < raised.height);
            cx.update_window(window, |_, win, cx| {
                win.dispatch_event(
                    gpui_kit::PlatformInput::MouseDown(gpui_kit::MouseDownEvent {
                        position,
                        button: gpui_kit::MouseButton::Left,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                assert_eq!(workspace.read(cx).active, 0);
                assert_eq!(painted_tabs(win, cx, bottom), [raised, hovered]);
            })
            .unwrap();
            let pressed = frame(cx, 65, false)[1];
            assert!(hovered.lightness < pressed.lightness && pressed.lightness < raised.lightness);
            assert!(hovered.height < pressed.height && pressed.height < raised.height);
            cx.update_window(window, |_, win, cx| {
                win.dispatch_event(
                    gpui_kit::PlatformInput::MouseUp(gpui_kit::MouseUpEvent {
                        position,
                        button: gpui_kit::MouseButton::Left,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                assert_eq!(workspace.read(cx).active, 1);
                assert_eq!(painted_tabs(win, cx, bottom), [raised, pressed]);
                win.simulate_mouse_move(point(px(1.), px(1.)), cx);
            })
            .unwrap();
            let rising = frame(cx, 42, false);
            assert!(
                pressed.lightness < rising[1].lightness && rising[1].lightness < raised.lightness
            );
            assert_eq!(frame(cx, 110, false), [rest, raised]);
            frame(cx, 0, true);
            assert_eq!(frame(cx, 150, false), baseline);
            cx.update(|cx| cx.set_reduce_motion(true));
            assert_eq!(frame(cx, 0, true), [rest, raised]);
            assert_eq!(frame(cx, 70, false), [rest, raised]);
            assert_eq!(frame(cx, 0, true), baseline);
        }
    }
}
