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
    Foundation::{HWND, POINT},
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
    UI::WindowsAndMessaging::{
        GA_ROOT, GetAncestor, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
        WindowFromPoint,
    },
};

#[test]
#[ignore = "Run alone on a Windows desktop. Opens three temporary, visible windows."]
fn captured_tab_release_moves_between_native_windows() {
    let (done, completion) = mpsc::channel();
    let ui = thread::Builder::new()
        .name("itinavis-tab-drag".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let _ = done.send(run());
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
    let area = win.viewport_size();
    let x = area.width - px(56.);
    let mut pos = POINT {
        x: (f32::from(x) * win.scale_factor()).round() as i32,
        y: (f32::from(area.height) * win.scale_factor() / 2.).round() as i32,
    };
    // Keep the temporary receiver exposed even if a desktop app covers the
    // test window. No system input or activation is needed.
    // SAFETY: target is the current live window and pos is stack-owned.
    unsafe {
        SetWindowPos(
            target,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
        if ClientToScreen(target, &mut pos) == 0 {
            return Err("Unable to resolve the receiver's position".into());
        }
        let hit = GetAncestor(WindowFromPoint(pos), GA_ROOT);
        if hit != target {
            return Err(format!(
                "The native receiver {target:p} is covered or unavailable at ({}, {}), hit {hit:p}",
                pos.x, pos.y
            ));
        }
    }
    Ok(pos)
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
    // Windows delivers button-up to the sender under capture, not the receiver.
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button,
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

fn run() -> Result<(), String> {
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
                let end = cx
                    .update_window(right.0, |_, win, _| receiver(win))
                    .map_err(|e| e.to_string())??;
                cx.update_window(left.0, |_, win, cx| drag(&left.1, end, win, cx))
                    .map_err(|e| e.to_string())??;
                wait_for_pair(right, left, original, true, cx).await?;
                // Release above both title bars. No third window exists until
                // the source handles this drop. The newly created window must
                // receive just the original live pane, with no placeholder.
                cx.update_window(right.0, |_, win, cx| {
                    let mut end = POINT {
                        x: 100,
                        y: -(win.scale_factor() * 64.).round() as i32,
                    };
                    // SAFETY: the source is live and end is stack-owned.
                    if unsafe { ClientToScreen(hwnd(win)?, &mut end) } == 0 {
                        return Err("Could not locate space outside the windows".into());
                    }
                    drag(&right.1, end, win, cx)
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
                wait_for_pair(&detached, right, original, true, cx).await?;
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
