mod system;
use super::*;
use gpui_kit::component::menu::PopupMenu;
pub(super) use system::FONT;

/// Keep the tab override separate so Reset always sees the latest settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FontSize {
    application: u16,
    ssh: Option<(u16, Source)>,
    tab: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Application,
    Servers,
    Profile,
    Tab,
}

impl Default for FontSize {
    fn default() -> Self {
        Self {
            application: Self::DEFAULT,
            ssh: None,
            tab: None,
        }
    }
}

impl FontSize {
    pub(crate) const DEFAULT: u16 = 14;
    pub(crate) const RANGE: std::ops::RangeInclusive<u16> = 8..=96;

    pub(crate) fn bounded(size: u16) -> u16 {
        size.clamp(*Self::RANGE.start(), *Self::RANGE.end())
    }

    pub(super) fn with_tab_size(mut self, pixels: u16) -> Self {
        self.tab = (pixels != self.configured().0).then_some(Self::bounded(pixels));
        self
    }

    pub(super) fn preserve_zoom(mut self, old: Self) -> Self {
        self.tab = old.tab;
        self
    }

    pub(crate) fn with_application(mut self, size: u16) -> Self {
        self.application = Self::bounded(size);
        self
    }

    pub(crate) fn ssh(profile: Option<u16>, servers: Option<u16>) -> Self {
        Self {
            ssh: profile
                .filter(|n| Self::RANGE.contains(n))
                .map(|n| (n, Source::Profile))
                .or_else(|| {
                    servers
                        .filter(|n| Self::RANGE.contains(n))
                        .map(|n| (n, Source::Servers))
                }),
            ..Self::default()
        }
    }

    fn configured(self) -> (u16, Source) {
        self.ssh.unwrap_or((self.application, Source::Application))
    }

    pub(super) fn pixels(self) -> u16 {
        self.tab.unwrap_or_else(|| self.configured().0)
    }

    pub(crate) fn description(self) -> String {
        let source = if self.tab.is_some() {
            Source::Tab
        } else {
            self.configured().1
        };
        let source = label(match source {
            Source::Application => "terminal.font_size.application",
            Source::Servers => "terminal.font_size.servers",
            Source::Profile => "terminal.font_size.profile",
            Source::Tab => "terminal.font_size.tab",
        });
        format!(
            "{} {} · {source}",
            self.pixels(),
            label("terminal.font_size.unit")
        )
    }

    fn change(&mut self, zoom: Zoom) -> bool {
        let before = self.tab;
        self.tab = match zoom {
            Zoom::Step(delta) => {
                let size = Self::bounded(self.pixels().saturating_add_signed(delta));
                (size != self.configured().0).then_some(size)
            }
            Zoom::Reset => None,
        };
        before != self.tab
    }
}

#[derive(Clone, Copy)]
pub(super) enum Zoom {
    Step(i16),
    Reset,
}

impl Zoom {
    pub(super) fn modifier(mods: Modifiers, mac: bool) -> bool {
        if mac {
            mods.platform && !mods.control && !mods.alt
        } else {
            mods.control && !mods.platform && !mods.alt
        }
    }

    pub(super) fn key(key: &Keystroke, mac: bool) -> Option<Self> {
        let mods = key.modifiers;
        if !Self::modifier(mods, mac) {
            return None;
        }
        match key.key.as_str() {
            "+" | "=" => Some(Self::Step(1)),
            "-" if !mods.shift => Some(Self::Step(-1)),
            // GPUI may fold Shift into the printable character on macOS.
            "0" if mods.shift == mac => Some(Self::Reset),
            ")" if mac => Some(Self::Reset),
            _ => None,
        }
    }
}

impl Shell {
    #[cfg(test)]
    pub(crate) fn set_ssh_font_size(&mut self, size: FontSize, cx: &mut Context<Self>) {
        if self.appearance.size.ssh != size.ssh {
            self.appearance.size.ssh = size.ssh;
            cx.notify();
        }
    }

    pub(super) fn zoom(&mut self, zoom: Zoom, cx: &mut Context<Self>) {
        if !self.locked() && self.appearance.size.change(zoom) {
            cx.notify();
        }
    }

    pub(super) fn font_size_menu(
        mut menu: PopupMenu,
        owner: &WeakEntity<Self>,
        size: FontSize,
        mac: bool,
    ) -> PopupMenu {
        menu = menu.separator().label(format!(
            "{} · {}",
            label("terminal.font_size.title"),
            size.description()
        ));
        for (command, key, zoom) in [
            (
                "terminal.font_size.increase",
                "Ctrl++ / Ctrl+=",
                Zoom::Step(1),
            ),
            ("terminal.font_size.decrease", "Ctrl+-", Zoom::Step(-1)),
            (
                "terminal.font_size.reset",
                if mac { "Ctrl+Shift+0" } else { "Ctrl+0" },
                Zoom::Reset,
            ),
        ] {
            let owner = owner.clone();
            let mut next = size;
            menu = menu.item(
                shortcut_item(command, key)
                    .disabled(!next.change(zoom))
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |s, cx| s.zoom(zoom, cx));
                    }),
            );
        }
        menu.label(label("terminal.font_size.wheel"))
    }
}

#[cfg(test)]
mod tests {
    use super::{FontSize, Settings, Source, Zoom};

    #[test]
    fn terminal_font_size_defaults_for_older_settings_and_validates_imports() {
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old.as_object_mut().unwrap().remove("terminal_font_size");
        let loaded: Settings = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(loaded.terminal_font_size, FontSize::system_default());
        for size in [7, 8, 96, 97] {
            old["terminal_font_size"] = size.into();
            assert_eq!(
                serde_json::from_value::<Settings>(old.clone()).is_ok(),
                matches!(size, 8 | 96)
            );
        }
    }

    #[test]
    fn terminal_font_size_zoom_is_bounded_and_reset_uses_the_latest_source() {
        for (profile, servers, expected) in [
            (Some(23), Some(23), (23, Source::Profile)),
            (Some(20), Some(18), (20, Source::Profile)),
            (None, Some(18), (18, Source::Servers)),
            (None, None, (15, Source::Application)),
        ] {
            let mut size = FontSize::ssh(profile, servers).with_application(12);
            assert!(size.change(Zoom::Step(i16::MAX)));
            assert_eq!(size.pixels(), 96);
            assert!(!size.change(Zoom::Step(1)));
            assert!(size.change(Zoom::Step(i16::MIN)));
            assert_eq!(size.pixels(), 8);
            assert!(!size.change(Zoom::Step(-1)));
            size = size.with_application(15);
            assert_eq!(size.pixels(), 8);
            assert!(size.change(Zoom::Reset));
            assert_eq!(size.configured(), expected);
            assert_eq!(size.pixels(), expected.0);
        }
    }
}
