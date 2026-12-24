use super::{Window, WindowMode};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    System::Threading::{GetStartupInfoW, STARTF_USESHOWWINDOW, STARTUPINFOW},
    UI::WindowsAndMessaging::{IsIconic, SW_SHOWNORMAL},
};

impl WindowMode for Window {
    fn minimized(&self) -> bool {
        let Ok(handle) = HasWindowHandle::window_handle(self) else {
            return false;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return false;
        };
        // SAFETY: the live GPUI window owns this HWND for the duration of the call.
        unsafe { IsIconic(handle.hwnd.get() as _) != 0 }
    }

    fn launcher_forces_normal_window() -> bool {
        // A shell launch can force the first ShowWindow to restore a window
        // created with WS_MAXIMIZE, losing its original normal rectangle.
        let mut info = STARTUPINFOW::default();
        // SAFETY: info is writable and none of its returned pointers are used.
        unsafe { GetStartupInfoW(&mut info) };
        info.dwFlags & STARTF_USESHOWWINDOW != 0 && i32::from(info.wShowWindow) == SW_SHOWNORMAL
    }
}
