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

#[cfg(all(test, target_os = "linux"))]
pub(in crate::tabs) use linux::PointerGrab;
#[cfg(all(test, windows))]
pub(in crate::tabs) use windows::PointerGrab;

trait WindowMotion: Default {
    #[cfg(all(test, any(windows, target_os = "linux")))]
    fn expose_receiver(_win: &Window) {}

    fn place(&self, win: &Window, origin: Point<Pixels>);

    fn pane_handle(handle: gpui_kit::Stateful<Div>) -> gpui_kit::Stateful<Div> {
        handle
    }
    fn pane_drag_cursor(_dragging: bool) {}

    fn capture_window_keys(root: Div) -> Div {
        root
    }

    fn accepts_drop(win: &Window) -> bool {
        win.is_visible()
    }

    fn window_stack(_win: &Window, cx: &mut App) -> Vec<AnyWindowHandle> {
        cx.window_stack().unwrap_or_default()
    }

    // Platforms without a capture-preserving way to conceal a window
    // leave it stationary while the pointer is over the destination.
    fn for_drag(_win: &Window) -> Self {
        Self::default()
    }

    fn accept_drag_move(&self) -> bool {
        true
    }

    fn set_over_target(&mut self, _over: bool) {}
}

#[cfg(all(test, any(windows, target_os = "linux")))]
pub(in crate::tabs) fn expose_receiver(win: &Window) {
    Desktop::expose_receiver(win);
}

pub(super) fn pane_handle(handle: gpui_kit::Stateful<Div>) -> gpui_kit::Stateful<Div> {
    Desktop::pane_handle(handle)
}

pub(super) fn pane_drag_cursor(dragging: bool) {
    Desktop::pane_drag_cursor(dragging)
}

pub(super) fn capture_window_keys(root: Div) -> Div {
    Desktop::capture_window_keys(root)
}

pub(in crate::tabs) fn window_stack(win: &Window, cx: &mut App) -> Vec<AnyWindowHandle> {
    Desktop::window_stack(win, cx)
}

pub(in crate::tabs) fn accepts_drop(win: &Window) -> bool {
    Desktop::accepts_drop(win)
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
            motion: Motion(Desktop::for_drag(win)),
        }
    }

    pub(super) fn set_over_target(&mut self, over: bool) {
        self.motion.0.set_over_target(over);
    }

    pub(super) fn accept_drag_move(&self) -> bool {
        self.motion.0.accept_drag_move()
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
