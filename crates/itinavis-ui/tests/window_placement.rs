//! Exercise the real startup and shutdown paths with an isolated profile.
#![cfg(windows)]

use std::{
    fs,
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command},
    ptr::null_mut,
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, IsZoomed,
        PostMessageW, SC_MAXIMIZE, SC_RESTORE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER,
        SetProcessDPIAware, SetWindowPos, WM_CLOSE, WM_SYSCOMMAND,
    },
};

struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[track_caller]
fn wait_until(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "window timed out"
        );
        sleep(Duration::from_millis(50));
    }
}

unsafe extern "system" fn find_window(hwnd: HWND, data: isize) -> i32 {
    // SAFETY: EnumWindows runs synchronously with a unique pointer to this pair.
    let (pid, found) = unsafe { &mut *(data as *mut (u32, HWND)) };
    let mut owner = 0;
    // SAFETY: hwnd comes from EnumWindows, owner is writable.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == *pid && IsWindowVisible(hwnd) != 0 {
            *found = hwnd;
            return 0;
        }
    }
    1
}

impl App {
    fn open(profile: &Path) -> (Self, HWND) {
        // A normal launch from the shell can override the first ShowWindow.
        let mut app = App(Command::new(env!("CARGO_BIN_EXE_itinavis-ui"))
            .arg("--workspace")
            .arg(profile)
            .show_window(SW_SHOWNORMAL as u16)
            .spawn()
            .unwrap());
        let mut search: (u32, HWND) = (app.0.id(), null_mut());
        wait_until(|| {
            assert!(app.0.try_wait().unwrap().is_none());
            // SAFETY: search lives through the synchronous enumeration.
            unsafe { EnumWindows(Some(find_window), std::ptr::from_mut(&mut search) as isize) };
            !search.1.is_null()
        });
        sleep(Duration::from_millis(500));
        (app, search.1)
    }

    fn close(mut self, hwnd: HWND) {
        // SAFETY: only the child window receives the pointer-free close message.
        assert_ne!(unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) }, 0);
        wait_until(|| self.0.try_wait().unwrap().is_some());
        assert!(self.0.wait().unwrap().success());
    }
}

fn geometry(hwnd: HWND) -> (bool, [i32; 4]) {
    let mut r = RECT::default();
    // SAFETY: the test process owns the window and r is writable.
    unsafe {
        assert_ne!(GetWindowRect(hwnd, &mut r), 0);
        (IsZoomed(hwnd) != 0, [r.left, r.top, r.right, r.bottom])
    }
}

fn set_maximized(hwnd: HWND, maximized: bool) {
    let command = if maximized { SC_MAXIMIZE } else { SC_RESTORE };
    // SAFETY: this system command carries no pointers and targets only the test window.
    assert_ne!(
        unsafe { PostMessageW(hwnd, WM_SYSCOMMAND, command as usize, 0) },
        0
    );
    wait_until(|| geometry(hwnd).0 == maximized);
    sleep(Duration::from_millis(400));
}

fn fill_work_area(hwnd: HWND) -> [i32; 4] {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the monitor comes from the child, info is sized and writable.
    unsafe {
        let display = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        assert_ne!(GetMonitorInfoW(display, &mut info), 0);
        let r = info.rcWork;
        assert_ne!(
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER
            ),
            0
        );
        [r.left, r.top, r.right, r.bottom]
    }
}

fn read(profile: &Path, file: &str) -> serde_json::Value {
    serde_json::from_slice(&fs::read(profile.join(file)).unwrap()).unwrap()
}

#[test]
#[ignore = "Run on a Windows desktop. Opens temporary Itinavis windows."]
fn restart_preserves_main_window_with_and_without_tabs() {
    // SAFETY: this test runs in a dedicated process, before any window calls.
    unsafe { SetProcessDPIAware() };
    let profile = tempfile::tempdir().unwrap();
    let with_tabs = profile.path().join("restore-tabs");
    let without_tabs = profile.path().join("start-fresh");
    for (restore, dir) in [(true, &with_tabs), (false, &without_tabs)] {
        let (app, hwnd) = App::open(dir);
        assert_eq!(read(dir, "appearance")["restore_layout"], restore);
        let original = geometry(hwnd);
        assert!(!original.0);
        set_maximized(hwnd, true);
        let maximized = geometry(hwnd);
        app.close(hwnd);
        let saved = read(dir, "window.json");
        assert_eq!(saved["maximized"], true);
        assert!(saved["monitor"].is_string());
        assert_eq!(dir.join("workspace.json").exists(), restore);

        let (app, hwnd) = App::open(dir);
        wait_until(|| geometry(hwnd).0);
        assert_eq!(geometry(hwnd), maximized);
        set_maximized(hwnd, false);
        assert_eq!(geometry(hwnd), original);
        let work_area = fill_work_area(hwnd);
        assert_eq!(geometry(hwnd), (false, work_area));
        app.close(hwnd);
        let windowed = read(dir, "window.json");
        assert_eq!(windowed["maximized"], false);
        assert_eq!(windowed["monitor"], saved["monitor"]);

        let (app, hwnd) = App::open(dir);
        assert_eq!(geometry(hwnd), (false, work_area));
        app.close(hwnd);
        assert_eq!(read(dir, "window.json"), windowed);
        eprintln!("restore_layout={restore}, maximized={maximized:?}, windowed={work_area:?}");
        if restore {
            let mut settings = read(dir, "appearance");
            settings["restore_layout"] = false.into();
            // Start the other profile without a tab snapshot or its backup.
            fs::create_dir(&without_tabs).unwrap();
            fs::copy(dir.join("window.json"), without_tabs.join("window.json")).unwrap();
            fs::write(
                without_tabs.join("appearance"),
                serde_json::to_vec(&settings).unwrap(),
            )
            .unwrap();
        }
    }
}
