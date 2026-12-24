use super::{Window, WindowAttention};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FLASHW_STOP, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetForegroundWindow,
    SPI_GETFOREGROUNDFLASHCOUNT, SystemParametersInfoW,
};

pub(super) struct Request;

fn flash(window: &Window, flags: u32) -> Option<()> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    let hwnd = handle.hwnd.get() as _;
    let mut count = 0u32;
    // SAFETY: the borrowed window remains alive, and both buffers are valid for
    // the synchronous calls. FlashWindowEx returns the previous caption state.
    unsafe {
        if flags == FLASHW_TRAY
            && (GetForegroundWindow() == hwnd
                || SystemParametersInfoW(
                    SPI_GETFOREGROUNDFLASHCOUNT,
                    0,
                    (&raw mut count).cast(),
                    0,
                ) == 0
                || count == 0)
        {
            return None;
        }
        FlashWindowEx(&FLASHWINFO {
            cbSize: size_of::<FLASHWINFO>() as u32,
            hwnd,
            dwFlags: flags,
            uCount: count,
            dwTimeout: 0,
        });
    }
    Some(())
}

impl WindowAttention for Request {
    fn request(window: &Window) -> Option<Self> {
        flash(window, FLASHW_TRAY)?;
        Some(Self)
    }

    fn clear(self, window: &Window) {
        let _ = flash(window, FLASHW_STOP);
    }
}
