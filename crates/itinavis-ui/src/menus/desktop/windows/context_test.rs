//! Deliver VK_APPS only to a temporary Itinavis window. Never invoke a Shell verb.
use crate::{LocalFiles, Location, Settings, Workspace};
use gpui_kit::{
    AppContext, QuitMode, Window, application, component::WindowExt, test::TestWindowExt,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{path::Path, sync::Arc, time::Duration};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::VK_APPS,
        WindowsAndMessaging::{
            EndMenu, GUI_POPUPMENUMODE, GUITHREADINFO, GetGUIThreadInfo, GetWindowThreadProcessId,
            KillTimer, PostMessageW, SetTimer, WM_KEYDOWN, WM_KEYUP,
        },
    },
};

thread_local! {
    static MENUS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

// The native text menu suppresses notification messages. A timer also
// runs inside TrackPopupMenu, so it can observe and close both native menus.
unsafe extern "system" fn dismiss(hwnd: HWND, _: u32, _: usize, _: u32) {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the timer belongs to our test window. Never end another owner's menu.
    unsafe {
        let thread = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
        if thread != 0
            && GetGUIThreadInfo(thread, &mut info) != 0
            && info.flags & GUI_POPUPMENUMODE != 0
            && info.hwndMenuOwner == hwnd
            && EndMenu() != 0
        {
            MENUS.set(MENUS.get() + 1);
        }
    }
}

fn hwnd(win: &Window) -> HWND {
    let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(win).unwrap().as_raw() else {
        unreachable!()
    };
    raw.hwnd.get() as HWND
}

fn press_menu(win: &Window) {
    // SAFETY: these key messages carry no pointers and target only our own window.
    unsafe {
        assert_ne!(PostMessageW(hwnd(win), WM_KEYDOWN, VK_APPS as usize, 1), 0);
        assert_ne!(
            PostMessageW(
                hwnd(win),
                WM_KEYUP,
                VK_APPS as usize,
                0xc0000001u32 as isize
            ),
            0
        );
    }
}

#[test]
#[ignore = "Opens a temporary Itinavis window and dismisses its Windows Shell menu"]
fn menu_key_opens_the_configured_menu_for_the_marked_files() {
    let temp = tempfile::tempdir().unwrap();
    itinavis_config::set_workspace(temp.path().join("settings")).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().to_owned(),
    };
    let paths = ["first.txt", "second.txt", "other.txt"].map(|name| folder.path.join(name));
    for path in &paths {
        std::fs::write(path, b"example").unwrap();
    }
    let (done, check) = std::sync::mpsc::channel();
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
            settings.options.system_context_menu = true;
            settings.save().unwrap();
            let opened = Workspace::workspace_window(folder, cx);
            cx.spawn(async move |cx| {
                let (handle, workspace) = opened.await.unwrap();
                let wait = Duration::from_millis(600);
                cx.background_executor().timer(wait).await;
                let timer = cx
                    .update_window(handle, |_, win, _| {
                        // SAFETY: the timer callback remains valid until the test finishes.
                        unsafe { SetTimer(hwnd(win), 0x651, 30, Some(dismiss)) }
                    })
                    .unwrap();
                assert_ne!(timer, 0);
                for path in &paths[..2] {
                    cx.update_window(handle, |_, win, cx| {
                        win.render_frame(cx);
                        win.click(Arc::<Path>::from(path.as_path()), cx);
                        win.press("space", cx);
                    })
                    .unwrap();
                }
                for system in [true, false] {
                    cx.update_window(handle, |_, win, cx| {
                        workspace.update(cx, |w, cx| {
                            w.settings.options.system_context_menu = system;
                            let options = w.settings.options;
                            w.update_pane(cx, |p, cx| p.set_options(options, cx));
                        });
                        win.render_frame(cx);
                        win.click(Arc::<Path>::from(paths[0].as_path()), cx);
                        win.render_frame(cx);
                        win.hover(Arc::<Path>::from(paths[2].as_path()), cx);
                        press_menu(win);
                    })
                    .unwrap();
                    for _ in 0..10 {
                        cx.background_executor()
                            .timer(Duration::from_millis(150))
                            .await;
                        if !system || MENUS.get() > 0 {
                            break;
                        }
                    }
                    cx.update_window(handle, |_, win, cx| {
                        win.render_frame(cx);
                        assert_eq!(MENUS.get(), 1);
                        assert_eq!(win.try_find("popup-menu").is_some(), !system);
                        let pane = workspace.read(cx).active_pane(cx);
                        assert_eq!(pane.current().unwrap().path, paths[0]);
                        let selected = pane.selected_items();
                        assert_eq!(selected.len(), 2);
                        assert!(selected.iter().all(|e| paths[..2].contains(&e.path)));
                        win.press("escape", cx);
                    })
                    .unwrap();
                }
                cx.update_window(handle, |_, win, cx| win.press("ctrl-l", cx))
                    .unwrap();
                cx.background_executor().timer(wait).await;
                cx.update_window(handle, |_, win, cx| {
                    win.render_frame(cx);
                    assert!(win.has_focused_input(cx));
                    press_menu(win);
                })
                .unwrap();
                cx.background_executor().timer(wait).await;
                cx.update_window(handle, |_, win, cx| {
                    // SAFETY: the timer was installed on this same test window above.
                    unsafe { KillTimer(hwnd(win), timer) };
                    assert_eq!(MENUS.get(), 2);
                    assert!(win.has_focused_input(cx));
                    win.remove_window();
                })
                .unwrap();
                cx.background_executor().timer(wait).await;
                done.send(()).unwrap();
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    check.try_recv().unwrap();
}
