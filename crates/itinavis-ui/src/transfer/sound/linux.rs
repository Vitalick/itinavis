use super::{App, NotificationSound, Platform, console_bell};
use gpui_kit::Task;

impl NotificationSound for Platform {
    fn signal() {
        console_bell();
    }

    fn terminal_bell(cx: &App) {
        // Both terminal tabs and the preview use the UI thread's one player.
        // Cancelling its task stops the old process, including any pending fallback.
        thread_local! {
            static PLAYER: std::cell::RefCell<Option<Task<()>>> = const { std::cell::RefCell::new(None) };
        }
        drop(PLAYER.take());
        let task = cx.background_executor().spawn(async {
            let players: &[(&str, &[&str])] = &[
                ("canberra-gtk-play", &["-i", "bell-terminal"]),
                ("paplay", &["/usr/share/sounds/freedesktop/stereo/bell.oga"]),
                (
                    "pw-play",
                    &["/usr/share/sounds/freedesktop/stereo/bell.oga"],
                ),
            ];
            for (command, args) in players {
                if async_process::Command::new(command)
                    .args(*args)
                    .kill_on_drop(true)
                    .status()
                    .await
                    .is_ok_and(|s| s.success())
                {
                    return;
                }
            }
            Self::signal();
        });
        PLAYER.set(Some(task));
    }
}
