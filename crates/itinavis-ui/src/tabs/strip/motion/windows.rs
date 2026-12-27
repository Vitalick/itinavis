use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{CreateRectRgn, DeleteObject, GetWindowRgn, HRGN, SetWindowRgn},
    UI::WindowsAndMessaging::{
        GetWindowRect, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    },
};

#[derive(Default)]
pub(super) struct Desktop {
    source: HWND,
    // Some(null) means the source originally used the default rectangular frame.
    saved_region: Option<HRGN>,
}

#[cfg(test)]
pub(in crate::tabs) struct PointerGrab(HWND);

#[cfg(test)]
impl PointerGrab {
    pub(in crate::tabs) fn start(win: &Window) -> Self {
        let hwnd = native_window(win).unwrap();
        // SAFETY: this test owns the live source window on the current thread.
        unsafe {
            use windows_sys::Win32::UI::{
                Input::KeyboardAndMouse::SetCapture, Shell::SetWindowSubclass,
            };
            assert_ne!(SetWindowSubclass(hwnd, Some(Self::test_input), 0, 0), 0);
            SetCapture(hwnd);
        }
        Self(hwnd)
    }

    // Showing a preview under the stationary system cursor generates a fresh
    // WM_MOUSEMOVE with no buttons down. The test drives its own pointer via
    // GPUI, so keep that unrelated move out of the captured source window.
    unsafe extern "system" fn test_input(
        hwnd: HWND,
        message: u32,
        keys: usize,
        position: isize,
        _: usize,
        _: usize,
    ) -> isize {
        use windows_sys::Win32::UI::{Shell::DefSubclassProc, WindowsAndMessaging::WM_MOUSEMOVE};
        const MK_LBUTTON: usize = 1;
        if message == WM_MOUSEMOVE && keys & MK_LBUTTON == 0 {
            return 0;
        }
        // SAFETY: forward the original message within the subclass callback.
        unsafe { DefSubclassProc(hwnd, message, keys, position) }
    }

    #[track_caller]
    pub(in crate::tabs) fn assert_concealed(&self, concealed: bool) {
        use windows_sys::Win32::{
            Graphics::Gdi::NULLREGION, UI::Input::KeyboardAndMouse::GetCapture,
        };
        // SAFETY: the source is live and the scratch region stays test-owned.
        unsafe {
            assert_eq!(GetCapture(), self.0);
            let region = CreateRectRgn(0, 0, 0, 0);
            assert!(!region.is_null());
            let kind = GetWindowRgn(self.0, region);
            DeleteObject(region);
            assert_eq!(kind == NULLREGION, concealed);
        }
    }
}

#[cfg(test)]
impl Drop for PointerGrab {
    fn drop(&mut self) {
        // SAFETY: release only the capture established by this test.
        unsafe {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
            windows_sys::Win32::UI::Shell::RemoveWindowSubclass(self.0, Some(Self::test_input), 0);
            if GetCapture() == self.0 {
                ReleaseCapture();
            }
        }
    }
}

fn native_window(win: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(win).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

mod grip;

impl WindowMotion for Desktop {
    #[cfg(test)]
    fn expose_receiver(win: &Window) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_TOPMOST, SWP_NOMOVE};
        let hwnd = native_window(win).unwrap();
        // SAFETY: raise only the temporary test window without activating it.
        unsafe {
            assert_ne!(
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE
                ),
                0
            );
        }
    }

    fn pane_handle(handle: gpui_kit::Stateful<Div>) -> gpui_kit::Stateful<Div> {
        handle
            .on_hover(|over, _, cx| {
                if !cx.has_active_drag() {
                    grip::show(over.then_some(false));
                }
            })
            .on_mouse_move(|_, _, cx| {
                if !cx.has_active_drag() {
                    grip::show(Some(false));
                }
            })
    }

    fn pane_drag_cursor(dragging: bool) {
        grip::show(dragging.then_some(true));
    }

    fn for_drag(win: &Window) -> Self {
        Self {
            source: native_window(win).unwrap_or_default(),
            saved_region: None,
        }
    }

    fn set_over_target(&mut self, over: bool) {
        if self.source.is_null() || over == self.saved_region.is_some() {
            return;
        }
        // An empty region keeps the HWND mapped, focused and capturing mouse-up.
        // SAFETY: user32 validates the borrowed HWND. SetWindowRgn takes ownership
        // only on success. We own all other regions until transfer or deletion.
        unsafe {
            if let Some(saved) = self.saved_region {
                if SetWindowRgn(self.source, saved, 1) != 0 {
                    self.saved_region = None;
                }
                return;
            }
            let mut saved = CreateRectRgn(0, 0, 0, 0);
            if saved.is_null() {
                return;
            }
            if GetWindowRgn(self.source, saved) == 0 {
                DeleteObject(saved);
                saved = std::ptr::null_mut();
            }
            let empty = CreateRectRgn(0, 0, 0, 0);
            if !empty.is_null() && SetWindowRgn(self.source, empty, 1) != 0 {
                self.saved_region = Some(saved);
            } else {
                if !saved.is_null() {
                    DeleteObject(saved);
                }
                if !empty.is_null() {
                    DeleteObject(empty);
                }
            }
        }
    }

    fn place(&self, win: &Window, origin: Point<Pixels>) {
        let Some(hwnd) = native_window(win) else {
            return;
        };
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

impl Drop for Desktop {
    fn drop(&mut self) {
        self.set_over_target(false);
        if let Some(saved) = self.saved_region.take().filter(|r| !r.is_null()) {
            // SAFETY: restoration failed (e.g. HWND destroyed), so we still own it.
            unsafe { DeleteObject(saved) };
        }
    }
}
