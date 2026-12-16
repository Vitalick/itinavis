//! AppKit slides its title bar out of view in a native fullscreen Space.
//! Keep standard AppKit buttons in the workspace row below the menu bar.
use gpui_kit::{App, Div, NativeView, ParentElement, Styled, Window, div, px};
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::NSObject, sel,
};
use objc2_app_kit::{
    NSButton, NSWindow, NSWindowButton, NSWindowDidExitFullScreenNotification, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSNotificationCenter};
use std::ptr::NonNull;

define_class!(
    // SAFETY: NSObject has no subclassing requirements. AppKit sends button
    // actions and the window's fullscreen notification on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    struct ItinavisWindowButtons;

    impl ItinavisWindowButtons {
        #[unsafe(method(toggleScreen:))]
        fn toggle_screen(&self, sender: &NSButton) {
            if let Some(window) = sender.window() {
                window.toggleFullScreen(Some(sender));
            }
        }

        #[unsafe(method(closeWindow:))]
        fn close(&self, sender: &NSButton) {
            if let Some(window) = sender.window() {
                // Use the same should-close handler as the windowed button.
                window.performClose(Some(sender));
            }
        }

        #[unsafe(method(minimizeWindow:))]
        fn minimize(&self, sender: &NSButton) {
            let Some(window) = sender.window() else { return };
            // A fullscreen Space cannot be minimized. Wait for AppKit's
            // transition to finish rather than guessing its duration.
            let center = NSNotificationCenter::defaultCenter();
            // SAFETY: didExit: takes a notification from this NSWindow only.
            unsafe {
                center.removeObserver(self);
                center.addObserver_selector_name_object(
                    self, sel!(didExit:), Some(NSWindowDidExitFullScreenNotification), Some(&window)
                );
            }
            window.toggleFullScreen(Some(sender));
        }

        #[unsafe(method(didExit:))]
        fn did_exit(&self, event: &NSNotification) {
            // SAFETY: this object only observes its pending minimize request.
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(self) };
            if let Some(window) = event.object().and_then(|o| o.downcast::<NSWindow>().ok()) {
                window.miniaturize(None);
            }
        }
    }
);

pub(super) struct Controls {
    buttons: Vec<NativeView>,
    // NSControl.target is weak. Keep it alive for the life of this window.
    _target: Retained<ItinavisWindowButtons>,
}

impl Controls {
    pub(super) fn new(win: &mut Window, cx: &mut App) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: ItinavisWindowButtons inherits NSObject's default initializer.
        let target: Retained<ItinavisWindowButtons> =
            unsafe { msg_send![ItinavisWindowButtons::alloc(mtm), init] };
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        let mut buttons = Vec::new();
        for (kind, action) in [
            (NSWindowButton::CloseButton, sel!(closeWindow:)),
            (NSWindowButton::MiniaturizeButton, sel!(minimizeWindow:)),
            (NSWindowButton::ZoomButton, sel!(toggleScreen:)),
        ] {
            let button = NSWindow::standardWindowButton_forStyleMask(kind, style, mtm)?;
            // SAFETY: The target implements these three one-argument actions.
            // AppKit returns a new unattached NSButton. GPUI retains it.
            unsafe {
                button.setTarget(Some(&target));
                button.setAction(Some(action));
                buttons.push(NativeView::new(NonNull::from(&*button).cast(), win, cx).ok()?);
            }
        }
        Some(Self {
            buttons,
            _target: target,
        })
    }

    pub(super) fn update_background(&self, cx: &mut App) {
        use gpui_kit::component::ActiveTheme;
        for button in &self.buttons {
            button.set_background(cx.theme().title_bar, cx);
        }
    }

    pub(super) fn render(&self) -> Div {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .w(px(80.))
            .gap(px(6.))
            .children(
                self.buttons
                    .iter()
                    .map(|b| div().size(px(14.)).child(b.clone())),
            )
    }
}

pub(super) fn key(event: &gpui_kit::KeyDownEvent, win: &mut Window, cx: &mut App) {
    let key = &event.keystroke;
    let m = key.modifiers;
    if key.key == "f" && m.platform && m.control && !m.alt && !m.shift {
        win.toggle_fullscreen();
        win.prevent_default();
        cx.stop_propagation();
    }
}
