//! Character terminal sessions, emulation profiles and text runs.

pub mod history;
mod selection;
mod session;
pub use selection::Selection;
pub use session::{ConnectionEvent, ConnectionLog, Emulation, Session, SessionEnd, timestamp_ms};

use serde::{Deserialize, Serialize};
use std::{ops::Range, sync::LazyLock};
use vt100::{Color, Screen};

#[cfg(test)]
mod tests;

/// A terminal's default colors and the sixteen ANSI slots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    /// Follow the application's current theme.
    Theme,
    /// Dark text on white.
    Light,
    /// Light text on graphite.
    #[default]
    Dark,
    /// Green text on black.
    Green,
    /// Amber text on black.
    Amber,
    /// Warm light canvas with Solarized colors.
    SolarizedLight,
    /// Deep blue canvas with Solarized colors.
    SolarizedDark,
    /// Validated foreground and background independent of the application.
    Custom(Colors),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    foreground: u32,
    background: u32,
}

/// Optional per-session replacements for the selected scheme, in 0xRRGGBB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PaletteOverrides {
    pub foreground: Option<u32>,
    pub background: Option<u32>,
    pub ansi: Option<[u32; 16]>,
}

const MIN_TEXT: f32 = 4.5;

fn luminance(color: u32) -> f32 {
    // Truecolor programs can set a different pair on every cell. Resolve
    // the sRGB transfer curve once rather than exponentiating per glyph.
    static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|channel| {
            let value = channel as f32 / 255.;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        })
    });
    let [_, r, g, b] = color
        .to_be_bytes()
        .map(|channel| LINEAR[usize::from(channel)]);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn contrasting_ink(fill: f32) -> u32 {
    if contrast(0., fill) > contrast(1., fill) {
        0
    } else {
        0xffffff
    }
}

/// Preserve readable application colors. For an unreadable color, shade
/// toward black or white only as far as necessary, keeping its hue.
fn adjusted(color: u32, fill: f32, minimum: f32) -> u32 {
    if contrast(luminance(color), fill) >= minimum {
        return color;
    }
    let mut result = contrasting_ink(fill);
    let target = result & 255;
    let [_, r, g, b] = color.to_be_bytes();
    let (mut lo, mut hi) = (0, 255);
    while hi - lo > 1 {
        let amount = (lo + hi) / 2;
        let mix = |component: u8| {
            ((u32::from(component) * (255 - amount) + target * amount + 127) / 255) as u8
        };
        let candidate = u32::from_be_bytes([0, mix(r), mix(g), mix(b)]);
        if contrast(luminance(candidate), fill) >= minimum {
            hi = amount;
            result = candidate;
        } else {
            lo = amount;
        }
    }
    result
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

    /// Stable identifier for saved settings and connection profiles.
    pub fn key(self) -> &'static str {
        match self {
            Self::Theme => "terminal_theme",
            Self::Light => "terminal_light",
            Self::Dark => "terminal_dark",
            Self::Green => "terminal_green",
            Self::Amber => "terminal_amber",
            Self::SolarizedLight => "terminal_solarized_light",
            Self::SolarizedDark => "terminal_solarized_dark",
            Self::Custom(_) => "terminal_custom",
        }
    }

    /// Unknown settings follow the application theme.
    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.key() == key)
            .unwrap_or(Self::Theme)
    }

    /// Parse RRGGBB text and background colors. Require readable normal text.
    pub fn custom(foreground: &str, background: &str) -> Option<Self> {
        let parse = |value: &str| {
            let value = value.strip_prefix('#').unwrap_or(value);
            (value.len() == 6 && value.bytes().all(|c| c.is_ascii_hexdigit()))
                .then(|| u32::from_str_radix(value, 16).ok())?
        };
        let foreground = parse(foreground)?;
        let background = parse(background)?;
        (contrast(luminance(foreground), luminance(background)) >= MIN_TEXT).then_some(
            Self::Custom(Colors {
                foreground,
                background,
            }),
        )
    }

    pub fn custom_rgb(self) -> Option<(u32, u32)> {
        match self {
            Self::Custom(c) => Some((c.foreground, c.background)),
            _ => None,
        }
    }

    /// Resolve the scheme against the application colors in 0xRRGGBB format.
    pub fn palette(self, foreground: u32, background: u32, dark: bool) -> Palette {
        self.palette_with(foreground, background, dark, PaletteOverrides::default())
    }

    /// Apply session overrides before calculating contrast for every ANSI slot.
    pub fn palette_with(
        self,
        foreground: u32,
        background: u32,
        dark: bool,
        overrides: PaletteOverrides,
    ) -> Palette {
        self.styled_palette(
            foreground,
            background,
            dark,
            overrides,
            TextOptions::default(),
        )
    }

    /// Resolve colors and text attributes for a terminal profile.
    pub fn styled_palette(
        self,
        foreground: u32,
        background: u32,
        dark: bool,
        overrides: PaletteOverrides,
        options: TextOptions,
    ) -> Palette {
        let canvas = background;
        let (foreground, background, ansi) = match self {
            Self::Theme => (foreground, background, if dark { &DARK } else { &LIGHT }),
            Self::Light => (0x1b1c22, 0xffffff, &LIGHT),
            Self::Dark => (0xf1f2f6, 0x202020, &DARK),
            Self::Green => (0x74f499, 0x000000, &DARK),
            Self::Amber => (0xffbf55, 0x000000, &DARK),
            Self::SolarizedLight => (0x586e75, 0xfdf6e3, &SOLARIZED),
            Self::SolarizedDark => (0x93a1a1, 0x002b36, &SOLARIZED),
            Self::Custom(c) => (
                c.foreground,
                c.background,
                if luminance(c.background) < 0.18 {
                    &DARK
                } else {
                    &LIGHT
                },
            ),
        };
        let foreground = overrides.foreground.unwrap_or(foreground);
        let mut background = overrides.background.unwrap_or(background);
        if options.background_opacity < 100 {
            let percent = u32::from(options.background_opacity);
            let from = background.to_be_bytes();
            let to = canvas.to_be_bytes();
            background = u32::from_be_bytes(std::array::from_fn(|i| {
                ((u32::from(from[i]) * percent + u32::from(to[i]) * (100 - percent) + 50) / 100)
                    as u8
            }));
        }
        let ansi = overrides.ansi.unwrap_or(*ansi);
        // PSReadLine and ConPTY often send ANSI white (7 or 15) without a
        // background. Resolve those common single colors once per palette.
        let bg = luminance(background);
        let foreground = if options.dynamic {
            adjusted(foreground, bg, MIN_TEXT)
        } else {
            foreground
        };
        let fg = luminance(foreground);
        let mut ink = ansi;
        let mut on_fill = [foreground; 16];
        for (i, &color) in ansi.iter().enumerate() {
            let l = luminance(color);
            if contrast(l, bg) < MIN_TEXT {
                let fallback = if bg > fg { LIGHT[i] } else { DARK[i] };
                ink[i] = if overrides.ansi.is_some() {
                    // A custom slot may use a different hue than its conventional color.
                    adjusted(color, bg, MIN_TEXT)
                } else if contrast(luminance(fallback), bg) >= MIN_TEXT {
                    fallback
                } else if matches!(i, 0 | 7 | 8 | 15) {
                    foreground
                } else {
                    adjusted(color, bg, MIN_TEXT)
                };
            }
            if contrast(fg, l) < MIN_TEXT {
                on_fill[i] = contrasting_ink(l);
            }
        }
        Palette {
            options,
            blink_hidden: false,
            plain: Style {
                foreground,
                background,
                bold: false,
                italic: false,
                underline: false,
            },
            ansi,
            ink,
            on_fill,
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

/// Text rendering controls applied after VT color selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextOptions {
    /// Background coverage over the application canvas, in percent.
    pub background_opacity: u8,
    /// Allow SGR bold weight.
    pub bold: bool,
    /// Map bold indexed colors 0–7 to 8–15.
    pub bright_bold: bool,
    /// Respect terminal foreground and background colors.
    pub ansi: bool,
    /// Increase contrast on low-contrast pairs.
    pub dynamic: bool,
    /// Enable SGR 5 and 6.
    pub blink: bool,
    /// Color for bold text with default ink.
    pub bold_color: Option<u32>,
    /// Selection background.
    pub selection: Option<u32>,
    /// Cursor color.
    pub cursor: Option<u32>,
}

impl Default for TextOptions {
    fn default() -> Self {
        Self {
            bold: true,
            background_opacity: 100,
            bright_bold: false,
            ansi: true,
            dynamic: true,
            blink: false,
            bold_color: None,
            selection: None,
            cursor: None,
        }
    }
}

/// Resolved screen colors, independent of the window and transport.
#[derive(Clone, PartialEq, Eq)]
pub struct Palette {
    options: TextOptions,
    blink_hidden: bool,
    plain: Style,
    ansi: [u32; 16],
    ink: [u32; 16],
    on_fill: [u32; 16],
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
    /// Editable ANSI colors before per-cell contrast adjustment.
    pub fn ansi_colors(&self) -> [u32; 16] {
        self.ansi
    }

    /// Style inherited by unformatted text and the empty screen.
    pub fn plain(&self) -> Style {
        self.plain
    }

    /// Set the animation phase for blinking characters.
    pub fn set_blink_hidden(&mut self, hidden: bool) {
        self.blink_hidden = self.options.blink && hidden;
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

    /// Resolve colors and font attributes for painting or styled copying.
    pub fn style(&self, cell: &vt100::Cell, cursor: bool) -> Style {
        let options = self.options;
        let (mut fg, bg) = if options.ansi {
            (cell.fgcolor(), cell.bgcolor())
        } else {
            (Color::Default, Color::Default)
        };
        if cell.bold()
            && options.bright_bold
            && let Color::Idx(i @ 0..=7) = fg
        {
            fg = Color::Idx(i + 8);
        }
        let mut background = self.color(bg, self.plain.background);
        let mut foreground = match (fg, bg) {
            (Color::Default, _) if cell.bold() && options.bold_color.is_some() => {
                let ink = options.bold_color.unwrap_or(self.plain.foreground);
                if options.dynamic {
                    adjusted(ink, luminance(background), MIN_TEXT)
                } else {
                    ink
                }
            }
            (fg, _) if !options.dynamic => self.color(fg, self.plain.foreground),
            (Color::Default, Color::Default) => self.plain.foreground,
            // A solid Powerline arrow extends an adjacent background into
            // this cell. Adjusting its contrast would break that seam.
            (fg, _) if matches!(cell.contents(), "\u{e0b0}" | "\u{e0b2}") => {
                self.color(fg, self.plain.foreground)
            }
            (Color::Idx(i @ 0..=15), Color::Default) => self.ink[usize::from(i)],
            (Color::Default, Color::Idx(i @ 0..=15)) => self.on_fill[usize::from(i)],
            (fg, bg) => {
                let color = self.color(fg, self.plain.foreground);
                // Identical explicitly selected colors can intentionally
                // conceal text. A lone white or black ink on a matching theme
                // canvas, however, must remain readable.
                if fg != Color::Default && bg != Color::Default && color == background {
                    color
                } else {
                    adjusted(color, luminance(background), MIN_TEXT)
                }
            }
        };
        // SGR 2 reduces intensity independently of the chosen ink. Blend
        // toward the cell fill, keeping the same contrast floor as normal
        // text. Leave concealed text and solid Powerline joins untouched.
        if cell.dim()
            && foreground != background
            && !matches!(cell.contents(), "\u{e0b0}" | "\u{e0b2}")
        {
            let ink = foreground.to_be_bytes();
            let fill = background.to_be_bytes();
            let muted = std::array::from_fn(|i| {
                ((u16::from(ink[i]) * 3 + u16::from(fill[i]) * 2) / 5) as u8
            });
            foreground = u32::from_be_bytes(muted);
            if options.dynamic {
                foreground = adjusted(foreground, luminance(background), MIN_TEXT);
            }
        }
        if cell.inverse() {
            std::mem::swap(&mut foreground, &mut background);
        }
        if cursor {
            let concealed = foreground == background;
            let fill = luminance(background);
            background = if let Some(color) = options.cursor {
                color
            } else if contrast(luminance(self.plain.foreground), fill) >= 3. {
                self.plain.foreground
            } else {
                adjusted(self.ink[4], fill, 3.)
            };
            foreground = if concealed {
                background
            } else {
                adjusted(self.plain.background, luminance(background), MIN_TEXT)
            };
        }
        Style {
            foreground,
            background,
            bold: options.bold && cell.bold(),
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
        let (y, x) = screen.display_cursor_position();
        let x = x.min(cols.saturating_sub(1));
        let cursor = connected && !screen.hide_cursor() && screen.scrollback() == 0;
        let mut text = String::with_capacity(
            (usize::from(cols) + 1)
                .saturating_mul(usize::from(rows))
                .min(64 * 1024),
        );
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
                // Blank padding after short lines has no run unless the
                // cursor, a selection or the background makes it visible.
                if !cell.has_contents()
                    && !here
                    && selected.is_none()
                    && cell.bgcolor() == Color::Default
                    && !cell.inverse()
                {
                    text.push(' ');
                    continue;
                }
                let mut style = self.style(cell, here);
                if selected.is_some_and(|s| {
                    s.contains(row, col) || cell.is_wide() && s.contains(row, col + 1)
                }) {
                    let selection = self.options.selection.unwrap_or(self.ink[4]);
                    style.foreground = if style.foreground == style.background {
                        selection
                    } else if self.options.selection.is_some() {
                        contrasting_ink(luminance(selection))
                    } else {
                        self.plain.background
                    };
                    style.background = selection;
                    style.underline |= here;
                }
                let start = text.len();
                if self.blink_hidden && cell.blink() {
                    style.underline = false;
                    text.push_str(if cell.is_wide() { "  " } else { " " });
                } else if cell.has_contents() {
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
