use super::*;
use std::time::{Duration, Instant};

pub(crate) const FLASH: Duration = Duration::from_millis(450);

#[derive(Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Bell {
    Off,
    Audio,
    #[default]
    Visual,
    Both,
}

impl Bell {
    pub(crate) fn visual(self) -> bool {
        matches!(self, Self::Both | Self::Visual)
    }

    pub(crate) fn preview(self, cx: &App) {
        if matches!(self, Self::Both | Self::Audio) {
            play(cx);
        }
    }
}

#[cfg(any(test, windows))]
fn play(_: &App) {
    crate::transfer::signal(true);
}

#[cfg(all(not(test), not(windows)))]
fn play(cx: &App) {
    // The sound player may block until playback ends. Never stall the PTY.
    cx.background_executor()
        .spawn(async {
            #[cfg(target_os = "macos")]
            let players: &[(&str, &[&str])] =
                &[("/usr/bin/afplay", &["/System/Library/Sounds/Tink.aiff"])];
            #[cfg(not(target_os = "macos"))]
            let players: &[(&str, &[&str])] = &[
                ("canberra-gtk-play", &["-i", "bell-terminal"]),
                ("paplay", &["/usr/share/sounds/freedesktop/stereo/bell.oga"]),
                (
                    "pw-play",
                    &["/usr/share/sounds/freedesktop/stereo/bell.oga"],
                ),
            ];
            for (command, args) in players {
                if std::process::Command::new(command)
                    .args(*args)
                    .status()
                    .is_ok_and(|s| s.success())
                {
                    return;
                }
            }
            crate::transfer::signal(true);
        })
        .detach();
}

#[derive(Default)]
pub(super) struct Alerts {
    pub mode: Bell,
    pub muted: bool,
    pub flash: bool,
    pub new_output: bool,
    last: Option<Instant>,
}

impl Shell {
    pub(super) fn bell(&mut self, hidden: bool, cx: &mut Context<Self>) -> bool {
        let mode = self.alerts.mode;
        if mode == Bell::Off {
            return false;
        }
        let notify_strip = hidden && !self.bell_pending;
        self.bell_pending |= hidden;
        let now = Instant::now();
        if self
            .alerts
            .last
            .replace(now)
            .is_some_and(|t| now.duration_since(t) < FLASH)
        {
            return notify_strip;
        }
        if !self.alerts.muted {
            mode.preview(cx);
        }
        if mode.visual() && !hidden {
            self.alerts.flash = true;
            cx.spawn(async move |entity, cx| {
                cx.background_executor().timer(FLASH).await;
                let _ = entity.update(cx, |s, cx| {
                    s.alerts.flash = false;
                    cx.notify();
                });
            })
            .detach();
        }
        notify_strip
    }

    pub(crate) fn configure_terminal(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        self.alerts.mode = settings.terminal_bell;
        if self.alerts.mode == Bell::Off {
            self.bell_pending = false;
        }
        if !self.appearance.profile_font {
            self.appearance.family =
                Appearance::resolve(settings.terminal_font.as_deref(), self.appearance.face, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Bell, Directory};
    #[test]
    fn bell_is_a_parser_event_not_a_key_or_osc_terminator() {
        let mut parser = vt100::Parser::new_with_callbacks(3, 32, 20, Directory::default());
        parser.process(b"\x08\t\x1b]0;title\x07");
        assert!(!parser.callbacks().bell);
        parser.process(b"\x07");
        assert!(std::mem::take(&mut parser.callbacks_mut().bell));
        parser.process(b"\x1bg");
        assert!(parser.callbacks().bell);
        assert!(Bell::default().visual());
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
