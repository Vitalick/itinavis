use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::RECT,
    UI::WindowsAndMessaging::{
        GetWindowRect, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    },
};

#[derive(Default)]
pub(super) struct Desktop;

impl WindowMotion for Desktop {
    fn place(&self, win: &Window, origin: Point<Pixels>) {
        let Ok(RawWindowHandle::Win32(h)) = HasWindowHandle::window_handle(win).map(|h| h.as_raw())
        else {
            return;
        };
        let hwnd = h.hwnd.get() as _;
        let mut rect = RECT::default();
        let delta = origin - win.bounds().origin;
        let physical = |d: Pixels| (f32::from(d) * win.scale_factor()).round() as i32;
        // SAFETY: win keeps the HWND alive. Move the frame by the client delta
        // without changing activation, stacking order or mouse capture.
        unsafe {
            if GetWindowRect(hwnd, &mut rect) != 0 {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    rect.left + physical(delta.x),
                    rect.top + physical(delta.y),
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
                );
            }
        }
    }
}
