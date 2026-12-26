//! Run one native event loop. Input goes only to test windows, without moving
//! the system pointer or interacting with any installed workspace.
use super::{
    App, AppContext, Arc, AsyncApp, Bounds, LocalFiles, Location, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, QuitMode, Settings, Target, Window,
    WindowBounds, Workspace, application, point, px, size,
};
use crate::tabs::strip::motion::PointerGrab;
use gpui_kit::test::TestWindowExt;
use std::{sync::mpsc, time::Duration};

fn press(win: &mut Window, p: Point<Pixels>, cx: &mut App) {
    win.simulate_mouse_move(p, cx);
    win.render_frame(cx);
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: p,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    drag(win, p + point(px(12.), px(0.)), cx);
}

fn drag(win: &mut Window, p: Point<Pixels>, cx: &mut App) {
    win.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            pressed_button: Some(MouseButton::Left),
            position: p,
            ..Default::default()
        }),
        cx,
    );
    win.render_frame(cx);
    assert!(cx.has_active_drag());
}

fn release(win: &mut Window, p: Point<Pixels>, cx: &mut App) {
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: p,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    assert!(!cx.has_active_drag());
}

async fn settle(cx: &mut AsyncApp) {
    cx.background_executor()
        .timer(Duration::from_millis(350))
        .await;
}

#[test]
#[ignore = "Run alone on a Windows desktop or X11 with Xvfb"]
fn detach_return_and_move_last_tab_on_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (send, receive) = mpsc::channel();
    application()
        .with_assets(crate::icons::Icons)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::icons::init(cx);
            crate::bind_keys(cx);
            cx.set_reduce_motion(true);
            cx.set_quit_mode(QuitMode::Explicit);
            let mut settings = Settings::read();
            settings.configured = true;
            settings.command = true;
            settings.restore_layout = false;
            settings.tab_bar.hide_single = false;
            settings.show_tabs = true;
            settings.save().unwrap();
            let screen = cx.primary_display().unwrap().visible_bounds();
            let bounds = Bounds::new(
                screen.origin + point(px(35.), px(110.)),
                size(px(800.), px(550.)),
            );
            let opened = Workspace::open_native_window(
                folder,
                Some(WindowBounds::Windowed(bounds)),
                None,
                false,
                cx,
            );
            cx.spawn(async move |cx| {
                let (source, workspace) = opened.await.unwrap();
                settle(cx).await;
                let original = cx
                    .update_window(source, |_, win, cx| {
                        workspace.update(cx, |w, cx| {
                            w.create_tab(0, None, win, cx);
                            w.select_tab(0, win, cx);
                            w.files[&0].pane.entity_id()
                        })
                    })
                    .unwrap();
                settle(cx).await;
                for (bottom, return_to_strip) in [(true, true), (false, false)] {
                    let (start, outside, pointer) = cx
                        .update_window(source, |_, win, cx| {
                            workspace.update(cx, |w, cx| {
                                w.settings.tab_bar.bottom = bottom;
                                cx.notify();
                            });
                            win.render_frame(cx);
                            let y = if bottom {
                                win.viewport_size().height + px(42.)
                            } else {
                                px(-64.)
                            };
                            let outside = point(px(550.), y);
                            let tab = win.find(("tab", 0usize)).bounds().center();
                            press(win, tab, cx);
                            drag(win, outside, cx);
                            (tab, outside, win.bounds().origin + outside)
                        })
                        .unwrap();
                    settle(cx).await;
                    let other = cx.update(|cx| {
                        assert!(cx.has_active_drag());
                        assert_eq!(Workspace::workspaces(cx).count(), 1);
                        cx.windows()
                            .into_iter()
                            .find(|h| *h != source)
                            .expect("desktop preview before release")
                    });
                    cx.update_window(other, |_, win, cx| {
                        win.render_frame(cx);
                        assert!(win.is_visible());
                        check_preview(win, bottom, pointer);
                    })
                    .unwrap();
                    cx.update_window(source, |_, win, cx| {
                        if return_to_strip {
                            drag(win, start, cx);
                            release(win, start, cx);
                        } else {
                            release(win, outside, cx);
                        }
                    })
                    .unwrap();
                    settle(cx).await;
                    if return_to_strip {
                        cx.update(|cx| {
                            assert_eq!(cx.windows().len(), 1);
                            assert_eq!(workspace.read(cx).files.len(), 2);
                        });
                        continue;
                    }
                    let detached = cx.update(|cx| {
                        Target::for_handle(other, cx)
                            .unwrap()
                            .owner
                            .upgrade()
                            .unwrap()
                    });
                    let (origin, grab) = cx
                        .update_window(other, |_, win, cx| {
                            win.render_frame(cx);
                            let active = detached.read(cx).active;
                            assert_eq!(detached.read(cx).files[&active].pane.entity_id(), original);
                            let origin = win.bounds().origin;
                            let p = win.find(("tab", active)).bounds().center();
                            press(win, p, cx);
                            drag(win, p + point(px(36.), px(12.)), cx);
                            (origin, p)
                        })
                        .unwrap();
                    settle(cx).await;
                    cx.update_window(other, |_, win, cx| {
                        assert_ne!(win.bounds().origin, origin);
                        release(win, grab, cx);
                    })
                    .unwrap();
                    settle(cx).await;
                    return_last_tab(cx, source, &workspace, other, &detached, pointer).await;
                    cx.update(|cx| {
                        assert_eq!(Workspace::workspaces(cx).count(), 1);
                        assert_eq!(cx.windows().len(), 1);
                        let w = workspace.read(cx);
                        assert_eq!(w.files.len(), 3);
                        assert_eq!(w.files[&w.active].pane.entity_id(), original);
                    });
                }
                // Let the platform release the HWND and IME before thread-local
                // GPUI state is destroyed by the test harness.
                cx.update_window(source, |_, win, _| win.remove_window())
                    .unwrap();
                settle(cx).await;
                send.send(()).unwrap();
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    receive.try_recv().expect("native drag test did not finish");
}

async fn return_last_tab(
    cx: &mut AsyncApp,
    source: gpui_kit::AnyWindowHandle,
    workspace: &gpui_kit::Entity<Workspace>,
    other: gpui_kit::AnyWindowHandle,
    detached: &gpui_kit::Entity<Workspace>,
    pointer: Point<Pixels>,
) {
    let (a, c, group) = cx
        .update_window(source, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                let a = w.active;
                w.create_tab(a, None, win, cx);
                (a, w.active, w.group(a))
            })
        })
        .unwrap();
    settle(cx).await;
    let (target, end, original) = cx
        .update_window(source, |_, win, cx| {
            win.render_frame(cx);
            let last = win.find(("tab", c)).bounds();
            let cursor = win.bounds().origin + last.center();
            (
                cursor - point(px(10.), px(0.)),
                cursor + point(px(10.), px(0.)),
                last,
            )
        })
        .unwrap();
    for cancel in [true, false] {
        let (before, active, capture) = cx
            .update_window(other, |_, win, cx| {
                win.render_frame(cx);
                let before = win.bounds().origin;
                let active = detached.read(cx).active;
                let p = win.find(("tab", active)).bounds().center();
                let capture = PointerGrab::start(win);
                press(win, p, cx);
                drag(win, end - win.bounds().origin, cx);
                capture.assert_concealed(true);
                (before, active, capture)
            })
            .unwrap();
        cx.update_window(source, |_, win, cx| {
            win.render_frame(cx);
            let gap = win.find(("floating-tab", active)).bounds();
            assert!(gap.left() >= win.find(("tab", c)).bounds().right());
        })
        .unwrap();
        cx.update_window(other, |_, win, cx| {
            drag(win, target - win.bounds().origin, cx);
        })
        .unwrap();
        cx.update_window(source, |_, win, cx| {
            win.render_frame(cx);
            let gap = win.find(("floating-tab", active)).bounds();
            let last = win.find(("tab", c)).bounds();
            assert!(gap.left() >= win.find(("tab", a)).bounds().right());
            assert!(gap.right() <= last.left() && last.left() > original.left());
            assert_eq!(workspace.read(cx).groups[&group].tabs, [a, c]);
        })
        .unwrap();
        if cancel {
            cx.update_window(other, |_, win, cx| {
                drag(win, pointer - win.bounds().origin, cx);
                capture.assert_concealed(false);
            })
            .unwrap();
            settle(cx).await;
            cx.update_window(source, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(win.find(("tab", c)).bounds(), original);
            })
            .unwrap();
            cx.update_window(other, |_, win, cx| {
                drag(win, target - win.bounds().origin, cx);
                capture.assert_concealed(true);
                win.press("escape", cx);
                assert!(!cx.has_active_drag());
                capture.assert_concealed(false);
            })
            .unwrap();
            drop(capture);
            settle(cx).await;
            cx.update_window(other, |_, win, _| {
                assert_eq!(win.bounds().origin, before);
            })
            .unwrap();
        } else {
            // The source still owns capture  when releasing over the receiver.
            cx.update_window(other, |_, win, cx| {
                release(win, target - win.bounds().origin, cx);
            })
            .unwrap();
            drop(capture);
            settle(cx).await;
            cx.update(|cx| {
                let w = workspace.read(cx);
                assert_eq!(w.groups[&group].tabs, [a, w.active, c]);
            });
        }
    }
}

fn check_preview(win: &Window, bottom: bool, pointer: Point<Pixels>) {
    let content = win.find("detached-content").bounds();
    let strip = win.find("detached-strip").bounds();
    assert!(if bottom {
        strip.top() >= content.bottom()
    } else {
        strip.bottom() <= content.top()
    });
    assert!(win.find("command-footer").bounds().top() >= content.bottom());
    let tab = win.find(("floating-tab", 0usize));
    assert!(tab.visible());
    let center = win.bounds().origin + tab.bounds().center();
    assert!(
        (center.x - pointer.x).abs() <= px(2.) && (center.y - pointer.y).abs() <= px(2.),
        "bottom={bottom}, tab={center:?}, pointer={pointer:?}, frame={:?}, viewport={:?}",
        win.bounds(),
        win.viewport_size()
    );
}
