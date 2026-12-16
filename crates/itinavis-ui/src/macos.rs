use gpui_kit::{App, Window};

pub(super) fn key(event: &gpui_kit::KeyDownEvent, win: &mut Window, cx: &mut App) {
    let key = &event.keystroke;
    let m = key.modifiers;
    if key.key == "f" && m.platform && m.control && !m.alt && !m.shift {
        win.toggle_fullscreen();
        win.prevent_default();
        cx.stop_propagation();
    }
}
