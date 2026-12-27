use super::*;

pub(in crate::menus) struct NativeMenu;
impl DesktopMenu for NativeMenu {
    fn bind_context_menu_key(cx: &mut gpui_kit::App) {
        use gpui_kit::component::menu::ShowContextMenu;
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSApplication, NSEventType};

        // GPUI translates unnamed AppKit keys through the keyboard layout,
        // which can leave the Menu key on an external keyboard unnamed.
        const CONTEXT_MENU_KEY: u16 = 0x6e;
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        cx.intercept_keystrokes(move |key, win, cx| {
            let m = key.keystroke.modifiers;
            if m.control || m.alt || m.shift || m.platform {
                return;
            }
            if let Some(event) = NSApplication::sharedApplication(mtm).currentEvent()
                && event.r#type() == NSEventType::KeyDown
                && event.keyCode() == CONTEXT_MENU_KEY
            {
                win.dispatch_action(Box::new(ShowContextMenu), cx);
                win.prevent_default();
                cx.stop_propagation();
            }
        })
        .detach();
    }

    fn shortcut(item: Item) -> Option<&'static str> {
        (item == Item::Hidden).then_some("Ctrl+Shift+.")
    }
}
