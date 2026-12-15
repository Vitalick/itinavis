//! GPUI clips a drag badge at the edge of its source window. While Win32
//! captures the pointer, follow it with a small non-activating sketch instead.
//! The sketch never reads pixels, file names or terminal contents.
use super::{Pixels, Point, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    },
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        SetLayeredWindowAttributes, SetWindowPos, WS_BORDER, WS_CHILD, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
    },
};

pub(super) struct Placeholder {
    hwnd: HWND,
    width: i32,
    height: i32,
    offset: i32,
}

impl Placeholder {
    fn new(scale: f32, dark: bool) -> Option<Self> {
        // Built-in Win32 STATIC styles. The OS owns painting and the children.
        const SS_BLACKRECT: u32 = 4;
        const SS_GRAYRECT: u32 = 5;
        const SS_WHITERECT: u32 = 6;
        let scaled = |v: i32| (v as f32 * scale).round() as i32;
        let width = scaled(128);
        let height = scaled(76);
        let class = windows_sys::w!("STATIC");
        // SAFETY: STATIC is a system class. The unowned HWND never activates,
        // stays transparent to hit tests and is destroyed on the same thread.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                class,
                null(),
                WS_POPUP | WS_BORDER | if dark { SS_BLACKRECT } else { SS_WHITERECT },
                0,
                0,
                width,
                height,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        let tile = Self {
            hwnd,
            width,
            height,
            offset: scaled(14),
        };
        // SAFETY: hwnd is owned by tile. STATIC controls need no custom data.
        unsafe {
            if SetLayeredWindowAttributes(hwnd, 0, 207, LWA_ALPHA) == 0 {
                return None;
            }
            for (x, y, w, h) in [
                (7, 6, 42, 10),
                (7, 19, 112, 2),
                (10, 30, 73, 4),
                (10, 42, 88, 4),
                (10, 54, 51, 4),
            ] {
                CreateWindowExW(
                    0,
                    class,
                    null(),
                    WS_CHILD | WS_VISIBLE | SS_GRAYRECT,
                    scaled(x),
                    scaled(y),
                    scaled(w),
                    scaled(h),
                    hwnd,
                    null_mut(),
                    null_mut(),
                    null(),
                );
            }
        }
        Some(tile)
    }

    pub(super) fn follow(current: &mut Option<Self>, win: &Window, p: Point<Pixels>, dark: bool) {
        let Ok(RawWindowHandle::Win32(handle)) =
            HasWindowHandle::window_handle(win).map(|h| h.as_raw())
        else {
            return;
        };
        let scale = win.scale_factor();
        let mut pt = POINT {
            x: (f32::from(p.x) * scale).round() as i32,
            y: (f32::from(p.y) * scale).round() as i32,
        };
        // SAFETY: the source belongs to win, and pt is a writable local.
        if unsafe { ClientToScreen(handle.hwnd.get() as HWND, &mut pt) } == 0 {
            return;
        }
        if current.is_none() {
            *current = Self::new(scale, dark);
        }
        let Some(tile) = current else { return };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut x = pt.x + tile.offset;
        let mut y = pt.y + tile.offset;
        // SAFETY: info has the required size. Use physical desktop coordinates
        // throughout, including on monitors to the left of the primary display.
        unsafe {
            let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            if GetMonitorInfoW(monitor, &mut info) != 0 {
                if x + tile.width > info.rcMonitor.right {
                    x = pt.x - tile.width - tile.offset;
                }
                if y + tile.height > info.rcMonitor.bottom {
                    y = pt.y - tile.height - tile.offset;
                }
            }
            SetWindowPos(
                tile.hwnd,
                HWND_TOPMOST,
                x,
                y,
                tile.width,
                tile.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    #[cfg(test)]
    pub(super) fn visible(&self) -> bool {
        // SAFETY: self owns the live popup.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.hwnd) != 0 }
    }
}

impl Drop for Placeholder {
    fn drop(&mut self) {
        // SAFETY: the popup and its STATIC children are owned by this UI thread.
        unsafe { DestroyWindow(self.hwnd) };
    }
}
