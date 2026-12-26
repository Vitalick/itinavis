//! Terminal alerts and transfer notifications share one system fallback.
use gpui_kit::App;

#[cfg(all(not(test), not(any(windows, target_os = "macos"))))]
mod linux;
#[cfg(all(not(test), target_os = "macos"))]
mod macos;
#[cfg(all(not(test), windows))]
mod windows;

struct Platform;

trait NotificationSound {
    fn signal();

    fn terminal_bell(_: &App) {
        Self::signal();
    }
}

pub(crate) fn signal(enabled: bool) {
    if enabled {
        Platform::signal();
    }
}

pub(crate) fn terminal_bell(cx: &App) {
    Platform::terminal_bell(cx);
}

#[cfg(all(not(windows), not(test)))]
fn console_bell() {
    use std::io::IsTerminal;
    if std::io::stderr().is_terminal() {
        eprint!("\x07");
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static SIGNAL_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
impl NotificationSound for Platform {
    fn signal() {
        SIGNAL_COUNT.set(SIGNAL_COUNT.get() + 1);
    }
}

#[test]
fn disabled_notifications_do_not_play_a_signal() {
    let before = SIGNAL_COUNT.get();
    signal(false);
    assert_eq!(SIGNAL_COUNT.get(), before);
    signal(true);
    assert_eq!(SIGNAL_COUNT.get(), before + 1);
}
