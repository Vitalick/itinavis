//! Resolve only the requested display settings. Named tables stay in the
//! preview document and are never installed globally.
use super::{Node, Report, catalog::Preferences, field, scheme};
use crate::terminal::Face;
use std::collections::BTreeMap;

fn bytes(value: &str) -> Option<Vec<u8>> {
    if value.len() > 1024 {
        return None;
    }
    value
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(|s| {
            (s.len() == 2)
                .then(|| u8::from_str_radix(s, 16).ok())
                .flatten()
        })
        .collect()
}

// The v2 structure stores a LOGFONT with 32 UTF-16 (Windows) or UTF-32
// (Linux) code units starting at offset 28, optionally followed by point size.
fn normal_font(value: &str, wide: bool) -> Option<(String, u16, Option<Face>)> {
    let buf = bytes(value)?;
    let height = i32::from_le_bytes(buf.get(..4)?.try_into().ok()?);
    if !(-96..=-8).contains(&height) {
        return None;
    }
    let family = match (wide, buf.len()) {
        (false, 92 | 96) => {
            let units = buf[28..92]
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes);
            char::decode_utf16(units.take_while(|&unit| unit != 0))
                .collect::<Result<String, _>>()
                .ok()?
        }
        (true, 156 | 160) => {
            let units = buf[28..156]
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_le_bytes);
            units
                .take_while(|&unit| unit != 0)
                .map(char::from_u32)
                .collect::<Option<String>>()?
        }
        _ => return None,
    };
    let family = family.trim();
    if family.is_empty() || family.contains(char::is_control) {
        return None;
    }
    let weight = i32::from_le_bytes(buf[16..20].try_into().ok()?);
    let face = (0..=1000).contains(&weight).then(|| Face {
        weight: if weight == 0 { 400 } else { weight as u16 },
        italic: buf[20] != 0,
        underline: buf[21] != 0,
        strike: buf[22] != 0,
    });
    Some((family.to_owned(), (-height) as u16, face))
}

pub(super) fn font(node: Node<'_, '_>, prefs: &mut Preferences, report: &mut Report) {
    for (name, wide) in [("Normal Font v2", false), ("Linux Normal Font v2", true)] {
        if let Some((family, size, face)) =
            field(node, "binary", name).and_then(|v| normal_font(v, wide))
        {
            prefs.font_family = Some(family);
            prefs.font_size = Some(size);
            prefs.face = face;
            if face.is_some() {
                report.review.remove(name);
            }
            break;
        }
    }
}

type Palette = [u32; 16];

fn binary_palette(node: Node<'_, '_>) -> Option<Palette> {
    let data = bytes(field(node, "binary", "ANSI Color RGB")?)?;
    if data.len() != 64 {
        return None;
    }
    let mut colors = [0; 16];
    for (value, &[r, g, b, padding]) in colors.iter_mut().zip(data.as_chunks::<4>().0) {
        if padding != 0 {
            return None;
        }
        *value = u32::from_be_bytes([0, r, g, b]);
    }
    Some(colors)
}

fn hex_colors<'a>(mut fields: impl Iterator<Item = &'a str>) -> Option<Palette> {
    let mut colors = [0; 16];
    for color in &mut colors {
        let field = fields.next()?;
        let rgb = field.trim().strip_suffix("00")?;
        if rgb.len() != 6 || !rgb.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        *color = u32::from_str_radix(rgb, 16).ok()?;
    }
    Some(colors)
}

#[derive(Default)]
pub(super) struct Colors<'a> {
    schemes: BTreeMap<&'a str, Option<(u32, u32, &'a str)>>,
    palettes: BTreeMap<&'a str, Option<Palette>>,
    global: Option<Palette>,
}

impl<'a> Colors<'a> {
    pub(super) fn read(root: Node<'a, '_>) -> Self {
        let mut colors = Self::default();
        let Some(global) = root
            .children()
            .find(|n| n.has_tag_name("key") && n.attribute("name") == Some("Global"))
        else {
            return colors;
        };
        for array in global.children().filter(|n| n.has_tag_name("array")) {
            let kind = array.attribute("name");
            if !matches!(kind, Some("Color Schemes" | "ANSI Color Palettes")) {
                continue;
            }
            for value in array
                .children()
                .filter(|n| n.has_tag_name("string"))
                .filter_map(|n| n.text())
            {
                if value.len() > 1024 {
                    continue;
                }
                let mut fields = value.split(',').map(str::trim);
                let Some(name) = fields.next().filter(|s| !s.is_empty()) else {
                    continue;
                };
                if kind == Some("Color Schemes") {
                    // Flags, eight foreground attributes, eight backgrounds,
                    // then the optional ANSI palette. Attribute zero is normal text.
                    fields.next();
                    let entry = hex_colors(&mut fields).and_then(|colors| {
                        let linked = fields.next().unwrap_or("");
                        (fields.next().is_none() && colors[0] != colors[8])
                            .then_some((colors[0], colors[8], linked))
                    });
                    colors
                        .schemes
                        .entry(name)
                        .and_modify(|v| *v = None)
                        .or_insert(entry);
                } else {
                    let entry = hex_colors(&mut fields).filter(|_| fields.next().is_none());
                    colors
                        .palettes
                        .entry(name)
                        .and_modify(|v| *v = None)
                        .or_insert(entry);
                }
            }
        }
        colors.global = field(global, "string", "Current ANSI Palette")
            .and_then(|name| colors.palette(name))
            .or_else(|| binary_palette(global));
        colors
    }

    fn palette(&self, name: &str) -> Option<Palette> {
        self.palettes.get(name).copied().flatten()
    }

    pub(super) fn apply(&self, node: Node<'_, '_>, prefs: &mut Preferences, report: &mut Report) {
        let ansi = field(node, "dword", "ANSI Color") != Some("0");
        let use_scheme =
            !ansi || field(node, "dword", "Color Scheme Overrides Ansi Color") != Some("0");
        let mut linked = None;
        if use_scheme && let Some(name) = field(node, "string", "Color Scheme") {
            match self.schemes.get(name).copied() {
                Some(Some((fg, bg, palette))) => {
                    prefs.foreground = Some(fg);
                    prefs.background = Some(bg);
                    linked = self.palette(palette);
                    if palette.is_empty() || linked.is_some() {
                        report.review.remove("Color Scheme");
                    }
                }
                Some(None) => {}
                None => {
                    if let Some(built_in) = scheme(name) {
                        prefs.terminal_scheme = Some(built_in.to_owned());
                        report.review.remove("Color Scheme");
                    }
                }
            }
            if prefs.foreground.is_some() || prefs.terminal_scheme.is_some() {
                report.review.remove("Color Scheme Overrides Ansi Color");
            }
        }
        if !ansi {
            return;
        }
        let local = binary_palette(node);
        prefs.ansi_colors = match field(node, "dword", "Use Global ANSI Colors") {
            Some("0") => local,
            Some("1") => linked.or(self.global),
            _ => linked.or(local),
        };
        if let Some(colors) = prefs.ansi_colors {
            report.review.remove("Use Global ANSI Colors");
            report.review.remove("ANSI Color");
            report.review.remove("ANSI Color RGB");
            if !use_scheme && colors[0] != colors[7] {
                prefs.foreground = Some(colors[7]);
                prefs.background = Some(colors[0]);
            }
        }
    }
}
