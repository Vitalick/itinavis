use super::*;

// Keep the user's choice of typeface, size and session encoding when switching colors.
const ANSI: [u32; 16] = [
    0x000000, 0x990000, 0x00a600, 0x999900, 0x0000b2, 0xb200b2, 0x00a6b2, 0xbfbfbf, 0x666666,
    0xe50000, 0x00d900, 0xe5e500, 0x0000ff, 0xe500e5, 0x00e5e5, 0xe5e5e5,
];
const CLEAR_DARK: [u32; 16] = [
    0x35424c, 0xb45648, 0x6caa71, 0xc4ac62, 0x6d96b4, 0xbd7bcd, 0x7ccbcd, 0xdee5eb, 0x465c6d,
    0xdf6c5a, 0x79be7e, 0xe5c872, 0x67b5ed, 0xd389e5, 0x84dde0, 0xe5eff5,
];
const CLEAR_LIGHT: [u32; 16] = [
    0x2d3840, 0xb45648, 0x6caa71, 0xc4ac62, 0x5685a8, 0xad64be, 0x69c6c9, 0xc1c8cc, 0x506573,
    0xdf6c5a, 0x79be7e, 0xe5c872, 0x49a2e1, 0xd389e5, 0x77e1e5, 0xd8e1e7,
];

// sRGB: background, text, bold text, selection, cursor. Opacity is a percentage.
#[rustfmt::skip]
const PRESETS: &[(&str, Scheme, [u32; 5], u8)] = &[
    ("Basic",          Scheme::Light, [0xffffff,0x000000,0x000000,0xb2d7ff,0x929292],100),
    ("Clear Dark",     Scheme::Dark,  [0x212734,0xe6e6e6,0xf0f0f0,0x334e5e,0x929292], 95),
    ("Clear Light",    Scheme::Light, [0xffffff,0x3a4851,0x313c44,0xe5ecf1,0x919191], 93),
    ("Grass",          Scheme::Dark,  [0x13773d,0xfff0a5,0xffb03b,0xb64926,0x8e2800],100),
    ("Homebrew",       Scheme::Green, [0x000000,0x28fe14,0x00f900,0x0c2eee,0x38fe27], 90),
    ("Man Page",       Scheme::Light, [0xfef49c,0x000000,0x000000,0xbfb875,0x929292],100),
    ("Novel",          Scheme::Light, [0xdfdbc3,0x4d2f2d,0x933a21,0x878563,0x3a2322],100),
    ("Ocean",          Scheme::Dark,  [0x2b66c9,0xffffff,0xffffff,0x2986ff,0x929292],100),
    ("Pro",            Scheme::Dark,  [0x000000,0xf4f4f4,0xffffff,0x525252,0x606060], 85),
    ("Red Sands",      Scheme::Dark,  [0x8e3527,0xd7c9a7,0xe6c72b,0x3d1916,0xffffff], 85),
    ("Silver Aerogel", Scheme::Light, [0x929292,0x000000,0xffffff,0x787a9c,0xe0e0e0], 50),
    ("Solid Colors",   Scheme::Light, [0xffffff,0x000000,0x000000,0xb2d7ff,0xcbcbcb],100),
];

pub(super) fn choices(base: &Design) -> Vec<(String, Design)> {
    let build = |scheme| Design {
        scheme,
        family: base.family.clone(),
        size: base.size,
        style: Style {
            face: base.style.face,
            options: Options {
                encoding: base.style.options.encoding,
                ..Default::default()
            },
            ..Style::default()
        },
    };
    let mut list = Vec::new();
    for &(name, scheme, [bg, fg, bold, selection, cursor], opacity) in PRESETS {
        let mut d = build(scheme);
        let style = &mut d.style;
        style.colors.foreground = Some(fg);
        style.colors.background = Some(bg);
        style.colors.ansi = Some(match name {
            "Clear Dark" => CLEAR_DARK,
            "Clear Light" => CLEAR_LIGHT,
            _ => ANSI,
        });
        let options = &mut style.options;
        options.text.bold_color = Some(bold);
        options.text.selection = Some(selection);
        options.text.cursor = Some(cursor);
        options.text.background_opacity = opacity;
        options.text.dynamic = !matches!(name, "Clear Dark" | "Clear Light");
        options.text.blink = true;
        options.blink_cursor = name == "Homebrew";
        options.smooth = !matches!(name, "Homebrew" | "Pro");
        if name == "Red Sands" {
            options.cursor = Cursor::Underline;
        }
        if name == "Solid Colors" {
            options.solid_colors = true;
            options.opacity = 100;
        }
        list.push((name.to_owned(), d));
    }
    // Use translation keys as stable IDs so that deletions survive a language change.
    list.extend(Scheme::ALL.map(|scheme| (scheme_label(scheme).to_owned(), build(scheme))));
    list
}

pub(super) fn display_name(key: &str) -> String {
    if Scheme::ALL.iter().any(|&s| scheme_label(s) == key) {
        label(key)
    } else {
        key.to_owned()
    }
}

impl Profiles {
    pub(super) fn entries(&self, current: &Design) -> Vec<(String, Design)> {
        let presets = choices(current);
        let mut entries: Vec<_> = self
            .iter()
            .filter_map(|(name, d)| {
                if presets.iter().any(|(key, _)| name == key) {
                    return None;
                }
                Some((name.clone(), d.clone()?))
            })
            .collect();
        entries.extend(presets.into_iter().filter_map(|(name, d)| {
            let d = self.get(&name).cloned().unwrap_or(Some(d))?;
            Some((name, d))
        }));
        entries
    }

    pub(super) fn remove_profile(&mut self, key: &str, current: &Design) {
        if choices(current).iter().any(|(id, _)| id == key) {
            self.insert(key.to_owned(), None);
        } else {
            self.remove(key);
        }
    }
}
