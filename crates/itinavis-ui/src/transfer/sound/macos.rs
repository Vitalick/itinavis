use super::{App, NotificationSound, Platform, console_bell};

impl NotificationSound for Platform {
    fn signal() {
        console_bell();
    }

    fn terminal_bell(_: &App) {
        objc2_app_kit::NSBeep();
    }
}
