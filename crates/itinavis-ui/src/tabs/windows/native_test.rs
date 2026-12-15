//! Real HWND hit testing with GPUI input, without moving the system pointer.
use super::{Settings, Workspace};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Entity, EntityId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Point, QuitMode, TitlebarOptions,
    Window, WindowBounds, WindowOptions, application, assets, point, px, size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
    UI::WindowsAndMessaging::{
        GA_ROOT, GetAncestor, GetClassNameW, GetClientRect, HWND_TOPMOST, IsIconic,
        IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WindowFromPoint,
    },
};

#[test]
#[ignore = "Run alone on a Windows desktop. Opens three temporary, visible windows."]
fn captured_tab_release_moves_between_native_windows() {
    check_drag(true);
}

#[test]
#[ignore = "Run alone on Windows. Sends a forwarded release directly to the second test window."]
fn forwarded_tab_release_moves_between_windows_and_detaches() {
    check_drag(false);
}

fn check_drag(captured_release: bool) {
    let (done, completion) = mpsc::channel();
    let ui = thread::Builder::new()
        .name("itinavis-tab-drag".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let _ = done.send(run(captured_release));
        })
        .unwrap();
    let result = completion
        .recv_timeout(Duration::from_secs(25))
        .expect("Windows event loop failed to exit in time");
    ui.join().unwrap();
    result.unwrap();
}

fn hwnd(win: &Window) -> Result<HWND, String> {
    match HasWindowHandle::window_handle(win).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => Ok(h.hwnd.get() as HWND),
        _ => Err("Expected a native Win32 window".into()),
    }
}

type Desktop = (AnyWindowHandle, Entity<Workspace>);

// Use a point near the exposed side of the receiver. The two windows may
// overlap on small displays. Verify native z-order before dispatching input.
fn receiver(win: &Window) -> Result<POINT, String> {
    let target = hwnd(win)?;
    let mut origin = POINT::default();
    let mut rect = RECT::default();
    // Keep the temporary receiver exposed even if a desktop app covers the
    // test window. No system input or activation is needed.
    // SAFETY: target is the current live window. The geometry and class
    // buffers are stack-owned and valid for each synchronous call.
    unsafe {
        let positioned = SetWindowPos(
            target,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
        if ClientToScreen(target, &mut origin) == 0 || GetClientRect(target, &mut rect) == 0 {
            return Err("Unable to resolve the receiver's position".into());
        }
        // A notification or a floating control can cover the old fixed point.
        // Only accept a real hit on the exposed half of the receiving window.
        let mut hit = std::ptr::null_mut();
        for x in [0.84, 0.68, 0.94, 0.56] {
            for y in [0.5, 0.33, 0.68, 0.24, 0.77] {
                let pos = POINT {
                    x: origin.x + (rect.right as f32 * x).round() as i32,
                    y: origin.y + (rect.bottom as f32 * y).round() as i32,
                };
                hit = GetAncestor(WindowFromPoint(pos), GA_ROOT);
                if hit == target {
                    return Ok(pos);
                }
            }
        }
        let mut class = [0u16; 128];
        let length = GetClassNameW(hit, class.as_mut_ptr(), class.len() as i32);
        Err(format!(
            "Receiver {target:p} at ({}, {}) {}x{}, positioned={positioned}, visible={}, minimized={}, hit {hit:p} ({})",
            origin.x,
            origin.y,
            rect.right,
            rect.bottom,
            IsWindowVisible(target),
            IsIconic(target),
            String::from_utf16_lossy(&class[..length as usize])
        ))
    }
}

fn begin_drag(
    source: &Entity<Workspace>,
    end: Point<gpui_kit::Pixels>,
    win: &mut Window,
    cx: &mut App,
) -> Result<(), String> {
    if Bounds::new(Point::default(), win.viewport_size()).contains(&end) {
        return Err("Drop must be outside of the source client".into());
    }
    let id = source.read(cx).active;
    let start = win
        .try_find(("tab", id))
        .ok_or("Source tab was not painted")?
        .bounds()
        .center();
    let button = MouseButton::Left;
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: start,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    for position in [start + point(px(12.), px(0.)), end] {
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(button),
                ..Default::default()
            }),
            cx,
        );
        if !cx.has_active_drag() {
            return Err("Tab drag did not start or ended before release".into());
        }
        win.render_frame(cx);
    }
    if !Workspace::drag_placeholder_visible(cx) {
        return Err("No desktop placeholder during captured tab drag".into());
    }
    Ok(())
}

fn release(win: &mut Window, end: Point<gpui_kit::Pixels>, cx: &mut App) -> Result<(), String> {
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: end,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    if cx.has_active_drag() {
        return Err("Active drag survived mouse-up".into());
    }
    if Workspace::drag_placeholder_visible(cx) {
        return Err("Desktop placeholder survived mouse-up".into());
    }
    Ok(())
}

fn drag(
    source: &Entity<Workspace>,
    mut end: POINT,
    win: &mut Window,
    cx: &mut App,
) -> Result<(), String> {
    let handle = hwnd(win)?;
    // SAFETY: handle belongs to win for this call and end is writable.
    if unsafe { ScreenToClient(handle, &mut end) } == 0 {
        return Err("Could not map receiver to the source client area".into());
    }
    let end = point(
        px(end.x as f32 / win.scale_factor()),
        px(end.y as f32 / win.scale_factor()),
    );
    begin_drag(source, end, win, cx)?;
    release(win, end, cx)
}

async fn wait_for_pair(
    filled: &Desktop,
    blank: &Desktop,
    original: EntityId,
    closed: bool,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        let visible = cx
            .update_window(filled.0, |_, win, cx| {
                let w = filled.1.read(cx);
                win.is_visible()
                    && w.files.len() == 1
                    && w.files
                        .get(&w.active)
                        .is_some_and(|s| s.pane.entity_id() == original)
                    && win
                        .try_find(("tab", w.active))
                        .is_some_and(|tab| tab.visible())
            })
            .map_err(|e| e.to_string())?;
        let state = cx.update_window(blank.0, |_, win, cx| {
            let w = blank.1.read(cx);
            win.is_visible()
                && w.files.is_empty()
                && w.groups.is_empty()
                && win
                    .try_find("empty-window")
                    .is_some_and(|body| body.visible())
        });
        let empty = if closed {
            state.is_err()
        } else {
            state.unwrap_or(false)
        };
        if visible && empty {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "Timed out waiting for original pane ({visible}) and empty window ({empty})"
            ));
        }
    }
}

fn run(captured_release: bool) -> Result<(), String> {
    let (send, receive) = mpsc::channel();
    application().with_assets(assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        cx.set_quit_mode(QuitMode::Explicit);
        crate::bind_keys(cx);
        cx.set_reduce_motion(true);
        // cfg(test) uses a per-thread temporary config directory. The empty
        // file source has no disk discovery, shell, network or system settings.
        let mut settings = Settings::read();
        settings.configured = true;
        settings.restore_layout = false;
        settings.save().unwrap();
        let screen = cx.primary_display().unwrap().visible_bounds();
        let width = (screen.size.width * 0.68).min(px(850.));
        let height = (screen.size.height - px(110.)).min(px(650.));
        let opened = [false, true].map(|empty| {
            let x = if empty {
                screen.right() - width - px(24.)
            } else {
                screen.left() + px(24.)
            };
            let bounds = Bounds::new(point(x, screen.top() + px(58.)), size(width, height));
            let options = WindowOptions {
                show: true,
                focus: !empty,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Itinavis - tab transfer test".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |win, cx| {
                let folder = crate::remote::channels::terminal_location().at("/test-tab".into());
                cx.new(|cx| Workspace::init_workspace(folder, true, empty, win, cx))
            })
        });
        cx.spawn(async move |cx| {
            let mut active = Vec::new();
            let result = async {
                for task in opened {
                    active.push(task.await.map_err(|e| e.to_string())?);
                }
                let (left, right) = (&active[0], &active[1]);
                let original = cx.update(|cx| left.1.read(cx).files[&0].pane.entity_id());
                wait_for_pair(left, right, original, false, cx).await?;
                if captured_release {
                    let ready = Instant::now() + Duration::from_secs(2);
                    let end = loop {
                        let hit = cx
                            .update_window(right.0, |_, win, _| receiver(win))
                            .map_err(|e| e.to_string())?;
                        if hit.is_ok() || Instant::now() >= ready {
                            break hit?;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(50))
                            .await;
                    };
                    cx.update_window(left.0, |_, win, cx| drag(&left.1, end, win, cx))
                        .map_err(|e| e.to_string())??;
                } else {
                    // This is the separate GPUI path for platforms which deliver
                    // mouse-up to the receiver, independent of desktop z-order.
                    cx.update_window(left.0, |_, win, cx| {
                        let end = point(win.viewport_size().width + px(25.), px(130.));
                        begin_drag(&left.1, end, win, cx)
                    })
                    .map_err(|e| e.to_string())??;
                    cx.update_window(right.0, |_, win, cx| {
                        let size = win.viewport_size();
                        release(win, point(size.width / 2., size.height / 2.), cx)
                    })
                    .map_err(|e| e.to_string())??;
                }
                wait_for_pair(right, left, original, true, cx).await?;
                let source = right;
                // Release above both title bars. No third window exists until
                // the source handles this drop. The newly created window must
                // receive just the original live pane, with no placeholder.
                cx.update_window(source.0, |_, win, cx| {
                    let mut end = POINT {
                        x: 100,
                        y: -(win.scale_factor() * 64.).round() as i32,
                    };
                    // SAFETY: the source is live and end is stack-owned.
                    if unsafe { ClientToScreen(hwnd(win)?, &mut end) } == 0 {
                        return Err("Could not locate space outside the windows".into());
                    }
                    drag(&source.1, end, win, cx)
                })
                .map_err(|e| e.to_string())??;
                let deadline = Instant::now() + Duration::from_secs(5);
                let detached = loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    if let Some(window) = cx.update(|cx| {
                        let registry = cx.global::<super::Windows>();
                        let new = registry
                            .0
                            .iter()
                            .find(|t| t.handle != left.0 && t.handle != right.0)?;
                        Some((new.handle, new.owner.upgrade()?))
                    }) {
                        break window;
                    }
                    if Instant::now() >= deadline {
                        return Err("Outside release failed to open a new window".into());
                    }
                };
                wait_for_pair(&detached, source, original, true, cx).await?;
                active.push(detached);
                Ok::<_, String>(())
            }
            .await;
            for (window, _) in active {
                let _ = cx.update_window(window, |_, win, _| win.remove_window());
            }
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let _ = send.send(result);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    receive
        .try_recv()
        .map_err(|_| "Window closed before transfer completed".to_owned())?
}
