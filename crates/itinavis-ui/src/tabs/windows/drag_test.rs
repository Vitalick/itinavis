//! Run one native event loop. Input goes only to test windows, without moving
//! the system pointer or interacting with any installed workspace.
use super::{
    App, AppContext, Arc, AsyncApp, Bounds, LocalFiles, Location, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, QuitMode, Settings, Target, Window,
    WindowBounds, Workspace, application, point, px, size,
};
use crate::tabs::strip::motion::{PointerGrab, expose_receiver};
use gpui_kit::test::TestWindowExt;
use std::{sync::mpsc, time::Duration};

fn press(win: &mut Window, p: Point<Pixels>, cx: &mut App) -> PointerGrab {
    let capture = PointerGrab::start(win);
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
    capture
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
    itinavis_config::set_workspace(dir.path().join("settings")).unwrap();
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
                    let (start, outside, pointer, capture) = cx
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
                            let capture = press(win, tab, cx);
                            drag(win, outside, cx);
                            (tab, outside, win.bounds().origin + outside, capture)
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
                    drop(capture);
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
                    for handle in ["tab", "grip"] {
                        let (origin, grab, capture) = cx
                            .update_window(other, |_, win, cx| {
                                win.render_frame(cx);
                                let active = detached.read(cx).active;
                                assert_eq!(
                                    detached.read(cx).files[&active].pane.entity_id(),
                                    original
                                );
                                let origin = win.bounds().origin;
                                let id = if handle == "grip" {
                                    detached.read(cx).group(active)
                                } else {
                                    active
                                };
                                let p = win.find((handle, id)).bounds().center();
                                let capture = press(win, p, cx);
                                drag(win, p + point(px(36.), px(12.)), cx);
                                (origin, p, capture)
                            })
                            .unwrap();
                        settle(cx).await;
                        cx.update_window(other, |_, win, cx| {
                            assert_eq!(cx.windows().len(), 2);
                            assert_ne!(win.bounds().origin, origin);
                            release(win, grab, cx);
                        })
                        .unwrap();
                        drop(capture);
                        settle(cx).await;
                        cx.update(|cx| assert_eq!(cx.windows().len(), 2));
                    }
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
            expose_receiver(win);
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
                let capture = press(win, p, cx);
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
            // The source still owns capture when releasing over the receiver.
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

#[test]
#[ignore = "Run on Windows or X11, optionally inside Test-OpenSSH.ps1"]
fn drag_pane_between_desktop_windows() {
    drag_pane(false);
}

#[test]
#[ignore = "Run alone on a Windows desktop or X11 with Xvfb"]
fn detach_pane_after_crossing_another_window() {
    drag_pane(true);
}

async fn verify_moved_shell(
    window: gpui_kit::AnyWindowHandle,
    shell: Option<&gpui_kit::Entity<crate::terminal::Shell>>,
    cx: &mut AsyncApp,
) {
    let Some(shell) = shell else { return };
    cx.update_window(window, |_, win, cx| {
        win.focus(&shell.read(cx).focus.clone(), cx);
        win.render_frame(cx);
        win.input("echo moved-$PANE_TEST", cx);
        win.press("enter", cx);
    })
    .unwrap();
    for _ in 0..15 {
        settle(cx).await;
        if cx.update(|cx| shell.read(cx).guide_output().contains("moved-preserved")) {
            eprintln!("SSH accepted input after the pane moved and retained the shell variable");
            return;
        }
    }
    panic!("No response from the original SSH session after moving the pane");
}

fn drag_pane(detach: bool) {
    use crate::terminal::Shell;
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let ssh = std::env::var_os("ITINAVIS_TEST_SSH_HOST").map(|_| {
        let root = std::path::PathBuf::from(std::env::var_os("ITINAVIS_WORKSPACE").unwrap());
        assert!(root.join("known_hosts").is_file());
        itinavis_config::set_workspace(root).unwrap();
        Shell::test_ssh_connection()
    });
    if ssh.is_none() {
        itinavis_config::set_workspace(dir.path().join("settings")).unwrap();
    }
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
            settings.restore_layout = false;
            settings.tab_bar.hide_single = false;
            settings.show_tabs = true;
            settings.save().unwrap();
            let screen = cx.primary_display().unwrap().visible_bounds();
            let width = ((screen.size.width - px(180.)) * 0.5).min(px(790.));
            let [left, right] = [px(20.), width + px(155.)].map(|x| {
                let bounds = Bounds::new(screen.origin + point(x, px(60.)), size(width, px(540.)));
                let mut options = gpui_kit::component::TitleBar::window_options();
                options.window_bounds = Some(WindowBounds::Windowed(bounds));
                let folder = folder.clone();
                gpui_kit::open_window(options, cx, move |win, cx| {
                    cx.new(|cx| Workspace::init_workspace(folder, true, false, win, cx))
                })
            });
            cx.spawn(async move |cx| {
                let (source, a) = left.await.unwrap();
                let (target, b) = right.await.unwrap();
                let (first, second, shell) = cx
                    .update_window(source, |_, win, cx| {
                        win.activate_window();
                        a.update(cx, |w, cx| {
                            w.create_tab(0, None, win, cx);
                            let second = w.active;
                            // Duplicate file tabs before attaching SSH. Duplicating a terminal
                            // would request another connection instead.
                            if detach {
                                w.create_tab(second, None, win, cx);
                                w.create_tab(second, None, win, cx);
                                w.move_tab(w.active, 0, None, super::Placement::Below, win, cx);
                            }
                            let session = ssh.as_ref().map(|connection| {
                                let remote = connection
                                    .terminal_with_size(Default::default(), 80, 24)
                                    .unwrap();
                                remote
                                    .send(b"export PANE_TEST=preserved\r".to_vec())
                                    .unwrap();
                                let owner = cx.weak_entity();
                                let shell =
                                    cx.new(|cx| Shell::new(remote, "SSH".into(), owner, cx));
                                let slot = w.files.get_mut(&second).unwrap();
                                slot.terminal_tab = true;
                                slot.shell = Some(shell.clone());
                                shell
                            });
                            w.groups.get_mut(&0).unwrap().set_marks(&[0], 0);
                            w.select_tab(second, win, cx);
                            (
                                w.files[&0].pane.entity_id(),
                                w.files[&second].pane.entity_id(),
                                session,
                            )
                        })
                    })
                    .unwrap();
                settle(cx).await;
                let edge = cx
                    .update_window(target, |_, win, cx| {
                        expose_receiver(win);
                        win.render_frame(cx);
                        let pane = b.read(cx).window_areas.bounds(0).unwrap();
                        win.bounds().origin + point(pane.left() + px(40.), pane.center().y)
                    })
                    .unwrap();
                for cancel in [true, false] {
                    let (capture, gap, origin) = cx
                        .update_window(source, |_, win, cx| {
                            win.render_frame(cx);
                            let origin = win.bounds().origin;
                            let grip = win.find(("grip", 0usize)).bounds().center();
                            let capture = press(win, grip, cx);
                            let gap = point(win.bounds().size.width + px(26.), px(200.));
                            drag(win, origin + gap - win.bounds().origin, cx);
                            (capture, gap, origin)
                        })
                        .unwrap();
                    settle(cx).await;
                    let moving = cx.update(|cx| {
                        if !detach {
                            assert_eq!(cx.windows().len(), 2);
                            return source;
                        }
                        cx.windows()
                            .into_iter()
                            .find(|h| *h != source && *h != target)
                            .expect("full pane window over the desktop")
                    });
                    let start = cx
                        .update_window(moving, |_, win, cx| {
                            win.render_frame(cx);
                            if !detach {
                                assert_ne!(win.bounds().origin, origin);
                                assert!(win.try_find("detached-content").is_none());
                                return win.bounds().origin;
                            }
                            assert!(win.find("detached-content").visible());
                            assert!(win.find(("floating-tab", 0usize)).visible());
                            assert!(win.find(("floating-tab", 1usize)).visible());
                            win.bounds().origin
                        })
                        .unwrap();
                    cx.update_window(source, |_, win, cx| {
                        drag(
                            win,
                            origin + gap + point(px(34.), px(0.)) - win.bounds().origin,
                            cx,
                        )
                    })
                    .unwrap();
                    settle(cx).await;
                    cx.update_window(moving, |_, win, _| assert!(win.bounds().origin.x > start.x))
                        .unwrap();
                    cx.update_window(source, |_, win, cx| {
                        drag(win, edge - win.bounds().origin, cx)
                    })
                    .unwrap();
                    settle(cx).await;
                    cx.update_window(target, |_, win, cx| {
                        win.render_frame(cx);
                        assert!(win.find("pane-drag-preview").visible());
                        assert_eq!(b.read(cx).files.len(), 1);
                    })
                    .unwrap();
                    if detach {
                        cx.update_window(source, |_, win, cx| drag(win, gap, cx))
                            .unwrap();
                        settle(cx).await;
                        let other = cx.update(|cx| {
                            assert_eq!(cx.windows().len(), 3);
                            cx.windows()
                                .into_iter()
                                .find(|h| *h != source && *h != target)
                                .unwrap()
                        });
                        cx.update_window(other, |_, win, cx| {
                            win.render_frame(cx);
                            assert!(win.find("detached-content").visible());
                            assert!(win.find(("floating-tab", 2usize)).visible());
                        })
                        .unwrap();
                        if !cancel {
                            cx.update_window(source, |_, win, cx| release(win, gap, cx))
                                .unwrap();
                            drop(capture);
                            settle(cx).await;
                            cx.update(|cx| {
                                assert_eq!(cx.windows().len(), 3);
                                assert_eq!(a.read(cx).files.len(), 1);
                                let dest = Target::for_handle(other, cx)
                                    .unwrap()
                                    .owner
                                    .upgrade()
                                    .unwrap();
                                let w = dest.read(cx);
                                assert_eq!(w.groups.len(), 1);
                                let pane = &w.groups[&w.group(w.active)];
                                assert_eq!(pane.tabs.len(), 3);
                                assert_eq!(w.files[&pane.tabs[0]].pane.entity_id(), first);
                                assert_eq!(pane.active, pane.tabs[1]);
                                assert_eq!(w.files[&pane.active].pane.entity_id(), second);
                                assert_eq!(w.files[&pane.active].shell, shell);
                                assert!(pane.marked.contains(&pane.tabs[0]));
                            });
                            verify_moved_shell(other, shell.as_ref(), cx).await;
                            return_detached_pane(cx, source, &a, other).await;
                            cx.update(|cx| {
                                let w = a.read(cx);
                                assert_eq!(w.files[&w.active].pane.entity_id(), second);
                                assert_eq!(w.files[&w.active].shell, shell);
                            });
                            for handle in [target, source] {
                                cx.update_window(handle, |_, win, _| win.remove_window())
                                    .unwrap();
                            }
                            settle(cx).await;
                            send.send(()).unwrap();
                            cx.update(|cx| cx.quit());
                            return;
                        }
                    }
                    cx.update_window(source, |_, win, cx| {
                        if cancel {
                            win.press("escape", cx);
                            assert!(!cx.has_active_drag());
                        } else {
                            release(win, edge - win.bounds().origin, cx);
                        }
                    })
                    .unwrap();
                    drop(capture);
                    settle(cx).await;
                    if cancel {
                        cx.update_window(source, |_, win, cx| {
                            assert_eq!(win.bounds().origin, origin);
                            let w = a.read(cx);
                            assert_eq!(w.files[&w.groups[&0].tabs[0]].pane.entity_id(), first);
                            assert_eq!(w.files[&w.active].pane.entity_id(), second);
                        })
                        .unwrap();
                        cx.update(|cx| {
                            assert_eq!(cx.windows().len(), 2);
                            assert_eq!(
                                a.read(cx).groups[&0].tabs.len(),
                                if detach { 3 } else { 2 }
                            );
                            assert_eq!(b.read(cx).groups[&0].tabs, [0]);
                        });
                    }
                }
                cx.update_window(target, |_, win, cx| {
                    win.render_frame(cx);
                    assert_eq!(cx.windows().len(), 1);
                    let w = b.read(cx);
                    assert_eq!(w.groups.len(), 2);
                    let group = w.group(w.active);
                    assert!(
                        w.window_areas.bounds(group).unwrap().left()
                            < w.window_areas.bounds(0).unwrap().left()
                    );
                    let pane = &w.groups[&group];
                    assert_eq!(pane.tabs.len(), 2);
                    assert_eq!(w.files[&pane.tabs[0]].pane.entity_id(), first);
                    assert!(pane.marked.contains(&pane.tabs[0]));
                    assert_eq!(w.files[&w.active].pane.entity_id(), second);
                    assert_eq!(w.files[&w.active].shell, shell);
                })
                .unwrap();
                verify_moved_shell(target, shell.as_ref(), cx).await;
                cx.update_window(target, |_, win, _| win.remove_window())
                    .unwrap();
                settle(cx).await;
                send.send(()).unwrap();
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    receive.try_recv().expect("native pane drag did not finish");
}

async fn return_detached_pane(
    cx: &mut AsyncApp,
    original: gpui_kit::AnyWindowHandle,
    workspace: &gpui_kit::Entity<Workspace>,
    detached: gpui_kit::AnyWindowHandle,
) {
    let (origin, group, pane) = cx
        .update_window(original, |_, win, cx| {
            expose_receiver(win);
            let w = workspace.read(cx);
            let group = w.group(w.active);
            (
                win.bounds().origin,
                group,
                w.window_areas.bounds(group).unwrap(),
            )
        })
        .unwrap();
    let capture = cx
        .update_window(detached, |_, win, cx| {
            let w = Target::for_handle(detached, cx)
                .unwrap()
                .owner
                .upgrade()
                .unwrap();
            let group = w.read(cx).group(w.read(cx).active);
            let grip = win.find(("grip", group)).bounds().center();
            press(win, grip, cx)
        })
        .unwrap();
    let bottom = point(pane.center().x, pane.bottom() - px(48.));
    for p in [
        pane.center(),
        point(pane.left() + px(40.), pane.center().y),
        bottom,
    ] {
        cx.update_window(detached, |_, win, cx| {
            drag(win, origin + p - win.bounds().origin, cx);
            capture.assert_concealed(true);
        })
        .unwrap();
        settle(cx).await;
        cx.update_window(original, |_, win, cx| {
            // Do not force a frame. Only the captured window gets pointer events.
            let preview = win.find("pane-drag-preview").bounds();
            assert!(
                (preview.left() - p.x).abs() < px(16.),
                "{preview:?} at {p:?}"
            );
            assert!(
                (preview.top() - p.y).abs() < px(16.),
                "{preview:?} at {p:?}"
            );
            assert_eq!(workspace.read(cx).files.len(), 1);
            assert!(cx.has_active_drag());
        })
        .unwrap();
    }
    cx.update_window(detached, |_, win, cx| {
        release(win, origin + bottom - win.bounds().origin, cx);
    })
    .unwrap();
    drop(capture);
    settle(cx).await;
    cx.update_window(original, |_, win, cx| {
        assert!(win.try_find("pane-drag-preview").is_none());
        let w = workspace.read(cx);
        assert_eq!(w.groups.len(), 2);
        let returned = w.group(w.active);
        assert_eq!(w.groups[&returned].tabs.len(), 3);
        assert!(
            w.window_areas.bounds(returned).unwrap().top()
                >= w.window_areas.bounds(group).unwrap().bottom()
        );
    })
    .unwrap();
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
