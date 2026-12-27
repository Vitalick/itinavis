use super::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSEventType, NSView, NSWindow};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[derive(Default)]
pub(super) struct Desktop {
    source: Option<Retained<NSWindow>>,
    saved_alpha: Option<f64>,
    last_drag_timestamp: Cell<Option<f64>>,
}

impl Desktop {
    fn accept_drag_event(&self, kind: NSEventType, timestamp: f64) -> bool {
        kind == NSEventType::LeftMouseDragged
            && self.last_drag_timestamp.replace(Some(timestamp)) != Some(timestamp)
    }
}

fn native_window(win: &Window) -> Option<Retained<NSWindow>> {
    let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(win).ok()?.as_raw() else {
        return None;
    };
    // SAFETY: GPUI owns a live NSView for the duration of this main-thread call.
    let view = unsafe { h.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

impl WindowMotion for Desktop {
    fn capture_window_keys(root: Div) -> Div {
        root.capture_key_down(fullscreen_key)
    }

    fn accepts_drop(win: &Window) -> bool {
        // GPUI reports a completely covered window as invisible, even
        // when the dragged window itself is the only thing covering it.
        native_window(win).map_or_else(
            || win.is_visible(),
            |w| w.isVisible() && !w.isMiniaturized() && w.isOnActiveSpace(),
        )
    }

    fn for_drag(win: &Window) -> Self {
        Self {
            source: native_window(win),
            saved_alpha: None,
            last_drag_timestamp: Cell::new(None),
        }
    }

    fn accept_drag_move(&self) -> bool {
        let Some(window) = &self.source else {
            return true;
        };
        // GPUI replays the last drag while the button is held. Once the window
        // moves, reusing those local coordinates would move it again or dock it.
        window.currentEvent().is_some_and(|event| {
            event.windowNumber() == window.windowNumber()
                && self.accept_drag_event(event.r#type(), event.timestamp())
        })
    }

    fn set_over_target(&mut self, over: bool) {
        let Some(window) = &self.source else { return };
        // Ordering the window out loses the captured mouse-up and key focus.
        if over && self.saved_alpha.is_none() {
            self.saved_alpha = Some(window.alphaValue());
            window.setAlphaValue(0.);
        } else if !over && let Some(alpha) = self.saved_alpha.take() {
            window.setAlphaValue(alpha);
        }
    }

    fn place(&self, win: &Window, origin: Point<Pixels>) {
        let Some(window) = native_window(win) else {
            return;
        };
        let delta = origin - win.bounds().origin;
        let mut frame = window.frame().origin;
        frame.x += f64::from(f32::from(delta.x));
        frame.y -= f64::from(f32::from(delta.y));
        window.setFrameOrigin(frame);
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.set_over_target(false);
    }
}

fn fullscreen_key(event: &gpui_kit::KeyDownEvent, win: &mut Window, cx: &mut App) {
    let key = &event.keystroke;
    let m = key.modifiers;
    if key.key == "f" && m.platform && m.control && !m.alt && !m.shift {
        win.toggle_fullscreen();
        win.prevent_default();
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::{Desktop, NSEventType};

    #[test]
    fn a_held_drag_applies_each_appkit_move_once() {
        let drag = Desktop::default();
        assert!(drag.accept_drag_event(NSEventType::LeftMouseDragged, 10.0));
        assert!(!drag.accept_drag_event(NSEventType::MouseMoved, 10.01));
        assert!(!drag.accept_drag_event(NSEventType::LeftMouseDragged, 10.0));
        assert!(drag.accept_drag_event(NSEventType::LeftMouseDragged, 10.016));
    }
}
