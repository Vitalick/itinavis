//! A real desktop loop, with no test renderer and no explicit frame requests.
use super::*;
use gpui_kit::{
    App, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, QuitMode, TitlebarOptions,
    Window,
};
use std::{thread, time::Instant};

#[test]
#[ignore = "Run alone on a Windows desktop. Opens one temporary, visible window."]
fn windows_repaints_file_selection_after_idle() {
    // Keep the timeout independent of the GPUI executor. A stalled native
    // message pump cannot drive a timer scheduled on that same pump.
    let (done, completion) = mpsc::channel();
    let ui = thread::Builder::new()
        .name("itinavis-input-check".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let _ = done.send(run_window());
        })
        .unwrap();
    let result = completion
        .recv_timeout(Duration::from_secs(25))
        .expect("Windows event loop failed to exit in time");
    ui.join().unwrap();
    result.unwrap();
}

// GPUI Fast can retain list rows in a scroll layer outside painted_quads().
// Observed::paint records visibility on the actual row, even in that layer.
fn painted(win: &Window, path: &Path) -> Option<bool> {
    win.try_find(Arc::<Path>::from(path))
        .filter(|row| row.visible())
        .and_then(|row| row.selected())
}

fn select_row(win: &mut Window, cx: &mut App, path: &Path) -> Result<(), String> {
    let target = painted(win, path);
    if target != Some(false) {
        return Err(format!(
            "Missing unselected target before input: {target:?}"
        ));
    }
    let position = win.find(Arc::<Path>::from(path)).bounds().center();
    let button = MouseButton::Left;
    // TestWindowExt::click would force a frame between events, hiding a stall.
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    Ok(())
}

async fn minimize_and_restore(
    window: gpui_kit::AnyWindowHandle,
    cx: &mut gpui_kit::AsyncApp,
) -> Result<(), String> {
    for visible in [false, true] {
        cx.update_window(window, |_, win, _| {
            if visible {
                win.activate_window();
            } else {
                win.minimize_window();
            }
        })
        .map_err(|e| e.to_string())?;
        // ShowWindowAsync queues both changes. Observe each one separately.
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(75))
                .await;
            if cx
                .update_window(window, |_, win, _| win.is_visible())
                .map_err(|e| e.to_string())?
                == visible
            {
                break;
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "Timed out waiting for window visibility = {visible}"
                ));
            }
        }
    }
    Ok(())
}

fn run_window() -> Result<(), String> {
    let (send, receive) = mpsc::channel();
    application().with_assets(assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        cx.set_quit_mode(QuitMode::Explicit);
        bind_keys(cx);
        cx.set_reduce_motion(true);
        // cfg(test) routes settings to a fresh per-thread temporary directory.
        // A secondary workspace bypasses restoration and transfer recovery.
        let mut settings = Settings::read();
        settings.configured = true;
        settings.restore_layout = false;
        settings.appearance = Appearance::Light;
        settings.save().unwrap();
        let options = WindowOptions {
            show: true,
            focus: true,
            titlebar: Some(TitlebarOptions {
                title: Some("Itinavis - window input test".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(40.), px(40.)),
                size(px(1000.), px(670.)),
            ))),
            ..Default::default()
        };
        let root = Path::new("/Проекты/Редактор");
        let paths = [root.join("Изображения"), root.join("Прототипы")];
        let opened = gpui_kit::open_window(options, cx, move |win, cx| {
            // The HWND exists but the scheduled ShowWindow has not run yet.
            // Let the VSync worker wake while the window is still hidden.
            thread::sleep(Duration::from_millis(250));
            let folder = Location {
                source: Arc::new(Examples),
                path: root.to_owned(),
            };
            cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
        });
        cx.spawn(async move |cx| {
            let mut active = None;
            let result = async {
                let (window, workspace) = opened.await.map_err(|e| e.to_string())?;
                active = Some(window);
                let deadline = Instant::now() + Duration::from_secs(7);
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(35))
                        .await;
                    let (ready, scene) = cx
                        .update_window(window, |_, win, cx| {
                            let ready = workspace.read(cx).active_pane(cx).ready();
                            (ready, paths.each_ref().map(|p| painted(win, p)))
                        })
                        .map_err(|e| e.to_string())?;
                    if ready && scene == [Some(false); 2] {
                        break;
                    }
                    if Instant::now() >= deadline {
                        return Err(format!(
                            "No initial frame (listing ready: {ready}, rows: {scene:?})"
                        ));
                    }
                }
                for (i, path) in paths.iter().enumerate() {
                    if i == 1 {
                        minimize_and_restore(window, cx).await?;
                    }
                    // This is longer than the worker's 40 ms idle threshold.
                    cx.background_executor()
                        .timer(Duration::from_millis(450))
                        .await;
                    cx.update_window(window, |_, win, cx| {
                        if !win.is_visible() || (i == 1 && painted(win, &paths[0]) != Some(true)) {
                            return Err("Missing visible scene or selection before input".to_owned());
                        }
                        select_row(win, cx, path)
                    })
                        .map_err(|e| e.to_string())??;
                    let deadline = Instant::now() + Duration::from_secs(4);
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(35))
                            .await;
                        let (model, target, other) = cx
                            .update_window(window, |_, win, cx| {
                                let model = workspace.read(cx).active_pane(cx).current()
                                    .is_some_and(|entry| entry.path == *path);
                                (model, painted(win, path), painted(win, &paths[1 - i]))
                            })
                            .map_err(|e| e.to_string())?;
                        if model && target == Some(true) && other == Some(false) {
                            break;
                        }
                        if Instant::now() >= deadline {
                            return Err(format!(
                                "Click {} after idle (model selected: {model}, target: {target:?}, other: {other:?})",
                                i + 1
                            ));
                        }
                    }
                }
                Ok(())
            }
            .await;
            if let Err(message) = &result {
                eprintln!("Windows input regression: {message}");
            }
            if let Some(window) = active {
                // GPUI queues HWND destruction on the Windows dispatcher.
                // Keep processing messages before COM tears down this thread.
                let _ = cx.update_window(window, |_, win, _| win.remove_window());
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
            }
            let _ = send.send(result);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    receive
        .try_recv()
        .map_err(|_| "Window closed before the check completed".to_owned())?
}
