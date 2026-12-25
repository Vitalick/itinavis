//! Desktop coordinates belong to the window system. Keep GPUI's drag capture
//! while following the pointer, so a sibling can still receive the same gesture.
use super::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Desktop;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::Desktop;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Desktop;

trait WindowMotion: Default {
    fn place(&self, win: &Window, origin: Point<Pixels>);
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
#[derive(Default)]
struct Desktop;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
impl WindowMotion for Desktop {
    fn place(&self, _: &Window, _: Point<Pixels>) {}
}

#[derive(Default)]
pub(super) struct Motion(Desktop);

impl Motion {
    pub(super) fn place(&self, win: &Window, origin: Point<Pixels>) {
        if !win.is_fullscreen() && win.bounds().origin != origin {
            self.0.place(win, origin);
        }
    }
}

pub(super) struct WholeWindow {
    original: Point<Pixels>,
    maximized: bool,
    grab: Point<Pixels>,
    motion: Motion,
}

impl WholeWindow {
    pub(super) fn new(win: &Window, grab: Point<Pixels>) -> Self {
        Self {
            original: win.bounds().origin,
            maximized: win.is_maximized(),
            grab,
            motion: Motion::default(),
        }
    }

    pub(super) fn follow(&self, win: &Window, p: Point<Pixels>) {
        let cursor = win.bounds().origin + p;
        if win.is_maximized() && !win.is_fullscreen() {
            win.zoom_window();
        }
        let mut grab = self.grab;
        let size = win.window_bounds().get_bounds().size;
        grab.x = grab.x.min(size.width - px(16.));
        grab.y = grab.y.min(size.height - px(16.));
        self.motion.place(win, cursor - grab);
    }

    pub(super) fn restore(&self, win: &Window) {
        if self.maximized {
            if !win.is_maximized() {
                win.zoom_window();
            }
        } else {
            self.motion.place(win, self.original);
        }
    }
}
