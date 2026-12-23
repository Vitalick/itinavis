use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Bell {
    Off,
    #[default]
    #[serde(alias = "visual", alias = "both")]
    Audio,
}

impl Bell {
    pub(crate) fn ring(self, cx: &App) {
        if self == Self::Audio {
            play(cx);
        }
    }
}

#[cfg(any(test, windows))]
fn play(_: &App) {
    crate::transfer::signal(true);
}

#[cfg(all(not(test), target_os = "macos"))]
fn play(_: &App) {
    objc2_app_kit::NSBeep();
}

#[cfg(not(any(test, windows, target_os = "macos")))]
fn play(cx: &App) {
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
        crate::transfer::signal(true);
    });
    PLAYER.set(Some(task));
}

#[derive(Default)]
pub(super) struct Alerts {
    pub mode: Bell,
    pub muted: bool,
    pub new_output: bool,
}

impl Alerts {
    pub(super) fn bell(&self, cx: &App) {
        if !self.muted {
            self.mode.ring(cx);
        }
    }
}

impl Shell {
    pub(super) fn configure_new_terminal(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        self.scheme = settings.scheme;
        self.appearance.inherit_colors(settings);
        self.appearance
            .options
            .clone_from(&settings.terminal_style.options);
        self.configure_terminal(settings, cx);
    }

    pub(crate) fn configure_terminal(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        self.alerts.mode = settings.terminal_bell;
        self.pointer.set_speed(settings.terminal_scroll_speed);
        // Keep the palette, cursor, wallpaper and encoding together until
        // the user explicitly applies a profile to this running session.
        self.appearance.inherit_font(settings, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Alerts, Bell, Directory};

    #[gpui_kit::test]
    fn successive_bells_restart_immediately_unless_muted_or_disabled(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use crate::transfer::SIGNAL_COUNT;
        cx.update(|cx| {
            let before = SIGNAL_COUNT.get();
            let mut alerts = Alerts {
                muted: true,
                ..Default::default()
            };
            alerts.bell(cx);
            alerts.muted = false;
            alerts.mode = Bell::Off;
            alerts.bell(cx);
            assert_eq!(SIGNAL_COUNT.get(), before);
            alerts.mode = Bell::Audio;
            alerts.bell(cx);
            assert_eq!(SIGNAL_COUNT.get(), before + 1);
            alerts.bell(cx);
            assert_eq!(SIGNAL_COUNT.get(), before + 2);
        });
    }

    #[test]
    fn bell_is_a_parser_event_not_a_key_or_osc_terminator() {
        let mut parser = vt100::Parser::new_with_callbacks(3, 32, 20, Directory::default());
        parser.process(b"\x08\t\x1b]0;title\x07");
        assert_eq!(parser.callbacks().bell_bytes, 0);
        parser.process(b"\x07");
        assert_eq!(std::mem::take(&mut parser.callbacks_mut().bell_bytes), 1);
        parser.process(b"\x1bg");
        assert_eq!(parser.callbacks().bell_bytes, 2);
    }

    #[test]
    fn bell_defaults_to_sound_and_reads_previous_settings() {
        assert!(Bell::default() == Bell::Audio);
        for mode in ["visual", "both", "audio", "off"] {
            let bell: Bell = serde_json::from_value(mode.into()).unwrap();
            let expected = if mode == "off" { "off" } else { "audio" };
            assert_eq!(serde_json::to_value(bell).unwrap(), expected);
        }
    }

    #[test]
    fn output_keeps_the_scrolled_view_until_the_user_returns() {
        let mut parser = vt100::Parser::new(3, 20, 20);
        parser.process(b"1\r\n2\r\n3\r\n4\r\n");
        parser.screen_mut().set_scrollback(1);
        let before = parser.screen().contents();
        parser.process(b"5\r\n6\r\n");
        assert_eq!(parser.screen().contents(), before);
        parser.screen_mut().set_scrollback(0);
        assert!(parser.screen().contents().contains('6'));
    }
}
