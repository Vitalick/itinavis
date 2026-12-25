use super::*;
use objc2_app_kit::NSView;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[derive(Default)]
pub(super) struct Desktop;

impl WindowMotion for Desktop {
    fn place(&self, win: &Window, origin: Point<Pixels>) {
        let Ok(RawWindowHandle::AppKit(h)) =
            HasWindowHandle::window_handle(win).map(|h| h.as_raw())
        else {
            return;
        };
        // SAFETY: GPUI owns a live NSView for the duration of this main-thread call.
        let view = unsafe { h.ns_view.cast::<NSView>().as_ref() };
        let Some(window) = view.window() else { return };
        let delta = origin - win.bounds().origin;
        let mut frame = window.frame().origin;
        frame.x += f64::from(f32::from(delta.x));
        frame.y -= f64::from(f32::from(delta.y));
        window.setFrameOrigin(frame);
    }
}
