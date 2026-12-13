//! Character terminal sessions, emulation profiles and text runs.

pub mod history;
mod selection;
mod session;
pub use selection::Selection;
pub use session::{Emulation, Session};

use std::ops::Range;
use vt100::{Color, Screen};

#[cfg(test)]
mod tests;

/// A terminal's default colors and the sixteen ANSI slots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    /// Follow the application's current theme.
    #[default]
    Theme,
    /// Dark text on white.
    Light,
    /// Light text on graphite.
    Dark,
    /// Green text on black.
    Green,
    /// Amber text on black.
    Amber,
    /// Warm light canvas with Solarized colors.
    SolarizedLight,
    /// Deep blue canvas with Solarized colors.
    SolarizedDark,
}

impl Scheme {
    /// Stable order for the scheme picker.
    pub const ALL: [Self; 7] = [
        Self::Theme,
        Self::Light,
        Self::Dark,
        Self::Green,
        Self::Amber,
        Self::SolarizedLight,
        Self::SolarizedDark,
    ];

    /// Stable identifier for settings and translations.
    pub fn key(self) -> &'static str {
        match self {
            Self::Theme => "terminal_theme",
            Self::Light => "terminal_light",
            Self::Dark => "terminal_dark",
            Self::Green => "terminal_green",
            Self::Amber => "terminal_amber",
            Self::SolarizedLight => "terminal_solarized_light",
            Self::SolarizedDark => "terminal_solarized_dark",
        }
    }

    /// Unknown settings follow the application theme.
    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.key() == key)
            .unwrap_or_default()
    }

    /// Resolve the scheme against the application colors in 0xRRGGBB format.
    pub fn palette(self, foreground: u32, background: u32, dark: bool) -> Palette {
        let (foreground, background, ansi) = match self {
            Self::Theme => (foreground, background, if dark { &DARK } else { &LIGHT }),
            Self::Light => (0x1b1c22, 0xffffff, &LIGHT),
            Self::Dark => (0xf1f2f6, 0x202020, &DARK),
            Self::Green => (0x74f499, 0x000000, &DARK),
            Self::Amber => (0xffbf55, 0x000000, &DARK),
            Self::SolarizedLight => (0x586e75, 0xfdf6e3, &SOLARIZED),
            Self::SolarizedDark => (0x93a1a1, 0x002b36, &SOLARIZED),
        };
        Palette {
            plain: Style {
                foreground,
                background,
                bold: false,
                italic: false,
                underline: false,
            },
            ansi,
        }
    }
}

const LIGHT: [u32; 16] = [
    0x16181d, 0xa6231b, 0x006442, 0x785000, 0x0057a8, 0x882478, 0x006570, 0xcacdd3, 0x555c69,
    0xc02e24, 0x007448, 0x8a5a00, 0x0067c0, 0x9c358c, 0x00717e, 0xffffff,
];
const DARK: [u32; 16] = [
    0x13151a, 0xff786c, 0x64d69e, 0xf4b446, 0x6dafff, 0xd192f8, 0x4fd1dc, 0xd4d7de, 0x939baa,
    0xffa099, 0x8af2bb, 0xffd574, 0x96ceff, 0xe9baff, 0x8cf1fc, 0xffffff,
];
const SOLARIZED: [u32; 16] = [
    0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5, 0x002b36,
    0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
];

/// Resolved screen colors, independent of the window and transport.
pub struct Palette {
    plain: Style,
    ansi: &'static [u32; 16],
}

/// Resolved attributes for one run of terminal text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    foreground: u32,
    background: u32,
    bold: bool,
    italic: bool,
    underline: bool,
}

impl Style {
    /// Text color in 0xRRGGBB format.
    pub fn foreground(self) -> u32 {
        self.foreground
    }

    /// Cell fill in 0xRRGGBB format.
    pub fn background(self) -> u32 {
        self.background
    }

    /// Whether this run uses bold text.
    pub fn is_bold(self) -> bool {
        self.bold
    }

    /// Whether this run uses italic text.
    pub fn is_italic(self) -> bool {
        self.italic
    }

    /// Whether this run is underlined.
    pub fn is_underlined(self) -> bool {
        self.underline
    }
}

impl Palette {
    /// Style inherited by unformatted text and the empty screen.
    pub fn plain(&self) -> Style {
        self.plain
    }

    fn color(&self, color: Color, default: u32) -> u32 {
        match color {
            Color::Default => default,
            Color::Idx(i @ 0..=15) => self.ansi[usize::from(i)],
            Color::Idx(i @ 16..=231) => {
                const LEVEL: [u8; 6] = [0, 95, 135, 175, 215, 255];
                let i = usize::from(i - 16);
                u32::from_be_bytes([0, LEVEL[i / 36], LEVEL[i / 6 % 6], LEVEL[i % 6]])
            }
            Color::Idx(i) => (8 + 10 * u32::from(i - 232)) * 0x010101,
            Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
        }
    }

    fn style(&self, cell: &vt100::Cell, cursor: bool) -> Style {
        let mut foreground = self.color(cell.fgcolor(), self.plain.foreground);
        let mut background = self.color(cell.bgcolor(), self.plain.background);
        if cell.inverse() {
            std::mem::swap(&mut foreground, &mut background);
        }
        if cursor {
            // Keep the block visible even over inverse text and matching cell colors.
            foreground = self.plain.background;
            background = if background == self.plain.foreground {
                self.ansi[4]
            } else {
                self.plain.foreground
            };
        }
        Style {
            foreground,
            background,
            bold: cell.bold(),
            italic: cell.italic(),
            underline: cell.underline(),
        }
    }

    /// Return visible text and non-default byte ranges, including colored blanks.
    /// A disconnected terminal retains its contents without the input cursor.
    pub fn render(&self, screen: &Screen, connected: bool) -> (String, Vec<(Range<usize>, Style)>) {
        self.render_selected(screen, connected, None)
    }

    /// Render the visible grid with an optional highlighted range.
    pub fn render_selected(
        &self,
        screen: &Screen,
        connected: bool,
        selected: Option<Selection>,
    ) -> (String, Vec<(Range<usize>, Style)>) {
        let (rows, cols) = screen.size();
        let (y, x) = screen.cursor_position();
        let x = x.min(cols.saturating_sub(1));
        let cursor = connected && !screen.hide_cursor() && screen.scrollback() == 0;
        let mut text = String::new();
        let mut runs: Vec<(Range<usize>, Style)> = Vec::new();
        for row in 0..rows {
            if row > 0 {
                text.push('\n');
            }
            let mut end = text.len();
            for col in 0..cols {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let here = cursor && row == y && (col == x || cell.is_wide() && col + 1 == x);
                let mut style = self.style(cell, here);
                if selected.is_some_and(|s| {
                    s.contains(row, col) || cell.is_wide() && s.contains(row, col + 1)
                }) {
                    style.foreground = self.plain.background;
                    style.background = self.plain.foreground;
                }
                let start = text.len();
                if cell.has_contents() {
                    text.push_str(cell.contents());
                } else {
                    text.push(' ');
                }
                if cell.has_contents() || here || style.background != self.plain.background {
                    end = text.len();
                }
                if style != self.plain && end == text.len() {
                    if let Some((range, previous)) = runs.last_mut()
                        && range.end == start
                        && *previous == style
                    {
                        range.end = end;
                    } else {
                        runs.push((start..end, style));
                    }
                }
            }
            text.truncate(end);
        }
        (text, runs)
    }
}
