//! Read-only parser for migrating a local file manager profile.

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1251, WINDOWS_1252};

use std::{collections::BTreeMap, io};
#[cfg(test)]
use std::{io::Read, path::Path};
mod columns;
#[path = "../register.rs"]
pub mod policy;
#[path = "../../../sdk/native/ini.rs"]
pub mod wire;
use wire::*;
mod tabs;
#[cfg(test)]
mod tests;

impl Profile {
    fn add(&mut self, section: &str, key: &str, change: Change) {
        self.settings.push(Setting {
            section: section.into(),
            key: key.into(),
            change,
        });
    }
    fn note(&mut self, section: &str, key: &str, reason: Reason) {
        if self.notes.len() < 2048 {
            self.notes.push(Note {
                section: section.into(),
                key: key.chars().take(80).collect(),
                reason,
            });
        }
    }
}

#[cfg(test)]
fn read(path: &Path, charset: Charset, display: Display) -> io::Result<Profile> {
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    parse(&bytes, charset, display)
}

type Section = BTreeMap<String, String>;
const CONFIG: &str = "configuration";
const LAYOUT: &str = "layout";
fn resolution(section: &str) -> Option<(u32, u32)> {
    let (a, b) = section.split_whitespace().next()?.split_once('x')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}
fn boolean(value: &str) -> Option<bool> {
    match value {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

pub fn parse(bytes: &[u8], charset: Charset, display: Display) -> io::Result<Profile> {
    let invalid = io::ErrorKind::InvalidData;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid.into());
    }
    let (codec, skip) = Encoding::for_bom(bytes).unwrap_or_else(|| {
        (
            match charset {
                Charset::Auto if bytes.starts_with(b"[\0") => UTF_16LE,
                Charset::Auto if bytes.starts_with(b"\0[") => UTF_16BE,
                Charset::Auto if std::str::from_utf8(bytes).is_err() => WINDOWS_1251,
                Charset::Auto | Charset::Utf8 => UTF_8,
                Charset::Cyrillic => WINDOWS_1251,
                Charset::Western => WINDOWS_1252,
                Charset::Utf16LE => UTF_16LE,
                Charset::Utf16BE => UTF_16BE,
            },
            0,
        )
    });
    let text = codec
        .decode_without_bom_handling_and_without_replacement(&bytes[skip..])
        .ok_or(invalid)?;
    if text.contains('\0') {
        return Err(invalid.into());
    }
    let mut sections = BTreeMap::<String, Section>::new();
    let mut section = None;
    let mut profile = Profile {
        encoding: codec.name().to_owned(),
        ..Default::default()
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        if line.starts_with('[') {
            let name = line
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .ok_or(invalid)?
                .trim()
                .to_lowercase();
            if name.is_empty() || name.len() > 160 || sections.len() > 4096 {
                return Err(invalid.into());
            }
            let known = matches!(
                name.as_str(),
                CONFIG
                    | LAYOUT
                    | "colors"
                    | "colorsdark"
                    | "left"
                    | "right"
                    | "lefttabs"
                    | "righttabs"
                    | "customfields"
                    | "allresolutions"
                    | "tabstops"
            ) || resolution(&name).is_some();
            section = if known {
                Some(sections.entry(name).or_default())
            } else {
                // No parsing or reporting of private values from non-settings sections.
                profile.note(&name, "", Reason::Ignored);
                None
            };
        } else if let Some(fields) = &mut section
            && let Some((key, value)) = line.split_once('=')
        {
            if value.len() > 65536 || key.len() > 256 || fields.len() > 32768 {
                return Err(invalid.into());
            }
            fields.insert(key.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    if sections.is_empty() && profile.notes.is_empty() {
        return Err(invalid.into());
    }
    let alternate = sections
        .get(CONFIG)
        .and_then(|s| s.get("alternateuserini"))
        .cloned();
    if let Some(file) = alternate.as_ref().filter(|v| !v.is_empty()) {
        profile.redirects.push((CONFIG.into(), file.clone()));
    }
    sections.retain(|name, fields| {
        let target = match fields.remove("redirectsection") {
            Some(path) => path,
            None if !matches!(name.as_str(), CONFIG | LAYOUT)
                && alternate.as_ref().is_some_and(|p| !p.is_empty()) =>
            {
                profile.note(name, "alternateuserini", Reason::Redirect);
                return false;
            }
            None => return true,
        };
        if target == "0" || target.is_empty() {
            return true;
        }
        let path = if target == "1" {
            alternate.clone().unwrap_or_default()
        } else {
            target
        };
        if !path.is_empty()
            && !profile
                .redirects
                .iter()
                .any(|(s, p)| s == name && *p == path)
        {
            profile.redirects.push((name.clone(), path));
        }
        profile.note(name, "redirectsection", Reason::Redirect);
        false
    });
    let config = sections.get(CONFIG);
    let per_display = config
        .and_then(|s| s.get("resolutionspecific"))
        .and_then(|s| boolean(s))
        .unwrap_or(true);
    let exact = sections
        .keys()
        .find(|name| resolution(name) == Some(display.resolution))
        .filter(|_| per_display);
    let chosen = exact.map(String::as_str).unwrap_or("allresolutions");
    for (name, fields) in &sections {
        match name.as_str() {
            CONFIG | LAYOUT | "colors" | "colorsdark" => profile.general(name, fields),
            "left" | "right" | "lefttabs" | "righttabs" | "customfields" | "tabstops" => (),
            _ if name == chosen || name == "allresolutions" => (),
            _ => profile.note(name, "", Reason::Resolution),
        }
    }
    let mut font = sections.get("allresolutions").cloned().unwrap_or_default();
    if let Some(exact) = exact {
        font.extend(sections[exact].clone());
    }
    profile.font(chosen, &font, sections.get("tabstops"), display);
    let sets = profile.column_sets(sections.get("customfields"));
    for (side, name) in ["left", "right"].into_iter().enumerate() {
        profile.pane(
            side,
            name,
            sections.get(name),
            sections.get(&format!("{name}tabs")),
            &sets,
        );
    }
    Ok(profile)
}

fn rgb(input: &str) -> Option<Option<u32>> {
    if input == "-1" {
        return Some(None);
    }
    let n = if let Some(hex) = input.strip_prefix('$') {
        u32::from_str_radix(hex, 16).ok()?
    } else {
        input.parse().ok()?
    };
    (n <= 0xff_ffff).then_some(Some(n.swap_bytes() >> 8))
}

impl Profile {
    fn general(&mut self, section: &str, fields: &Section) {
        for (k, v) in fields {
            let key = k.as_str();
            let flag = match (section, key) {
                (CONFIG, "showparentdirinroot") => Some("parent_at_root"),
                (CONFIG, "alwaystoroot") => Some("always_root"),
                (CONFIG, "showhiddendimmed") => Some("dim_hidden"),
                (CONFIG, "showhiddensystemoverlay") => Some("hidden_badge"),
                (LAYOUT, "drivebar1") => Some("pref_drive_bar"),
                (LAYOUT, "drivebar2") => Some("both_drive_bars"),
                (LAYOUT, "drivecombo") => Some("pref_drive_selector"),
                (LAYOUT, "directorytabs") => Some("pref_show_tabs"),
                (LAYOUT, "cmdline") => Some("command"),
                (LAYOUT, "buttonbar") => Some("top_bar"),
                (LAYOUT, "buttonbarvertical") => Some("side_bar"),
                (LAYOUT, "curdir") => Some("show_path_bar"),
                (LAYOUT, "breadcrumbbar") => Some("crumb_bar"),
                (LAYOUT, "tabheader") => Some("show_columns"),
                (LAYOUT, "keybuttons") => Some("buttons"),
                (LAYOUT, "statusbar") => Some("show_status"),
                ("colors" | "colorsdark", "inversecursor") => Some("solid_cursor"),
                ("colors" | "colorsdark", "inverseselection") => Some("solid_mark"),
                _ => None,
            };
            if let Some(label) = flag {
                if key == "drivebar2" && fields.get("drivebar1").map(String::as_str) != Some("1") {
                    self.note(section, key, Reason::Ignored);
                } else if let Some(value) = boolean(v) {
                    self.add(section, key, Change::Flag(label.into(), value));
                } else {
                    self.note(section, key, Reason::Invalid);
                }
                continue;
            }
            match (section, key) {
                (CONFIG, "dirbrackets" | "showhiddensystem") => {
                    let Ok(n @ 0..=3) = v.parse::<u8>() else {
                        self.note(section, key, Reason::Invalid);
                        continue;
                    };
                    let pairs = if key == "dirbrackets" {
                        [("brackets", n & 1 != 0), ("suffix_dir", n & 2 != 0)]
                    } else {
                        [
                            ("show_hidden", matches!(n, 1 | 2)),
                            ("show_system", matches!(n, 1 | 3)),
                        ]
                    };
                    for (id, value) in pairs {
                        self.add(section, key, Change::Flag(id.into(), value));
                    }
                }
                ("colors" | "colorsdark", _) => {
                    let tag = match key {
                        "forecolor" => "base_text",
                        "backcolor" => "base_bg",
                        "markcolor" => "marked_row",
                        "cursorcolor" => "cursor_row",
                        "cursortext" => "base_cursor_text",
                        _ => {
                            self.note(section, key, Reason::Unknown);
                            continue;
                        }
                    };
                    if let Some(value) = rgb(v) {
                        self.add(section, key, Change::Color(tag.into(), value));
                    } else {
                        self.note(section, key, Reason::Invalid);
                    }
                }
                (CONFIG, "resolutionspecific" | "alternateuserini") => (),
                _ => self.note(section, key, Reason::Unknown),
            }
        }
    }
}

/// Decode the borrowed profile synchronously and return its filtered preview.
///
/// # Safety
/// `bytes` must be readable for `len` bytes. The sink must consume the reply
/// before returning and accept the supplied context without unwinding.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_ini_v1(
    bytes: *const u8,
    len: usize,
    charset: u8,
    width: u32,
    height: u32,
    dpi: u16,
    ctx: *mut std::ffi::c_void,
    sink: Sink,
) -> bool {
    if bytes.is_null() || ctx.is_null() || len == 0 || len > MAX_BYTES as usize {
        return false;
    }
    let Some(&charset) = [
        Charset::Auto,
        Charset::Utf8,
        Charset::Cyrillic,
        Charset::Western,
        Charset::Utf16LE,
        Charset::Utf16BE,
    ]
    .get(charset as usize) else {
        return false;
    };
    // SAFETY: the input lives throughout the call and its length was bounded above.
    let bytes = unsafe { std::slice::from_raw_parts(bytes, len) };
    std::panic::catch_unwind(|| {
        let Ok(profile) = parse(
            bytes,
            charset,
            Display {
                resolution: (width, height),
                dpi,
            },
        ) else {
            return false;
        };
        let Ok(data) = serde_json::to_vec(&profile) else {
            return false;
        };
        if data.len() > MAX_REPLY {
            return false;
        }
        // SAFETY: data lives until the synchronous host callback returns.
        unsafe { sink(ctx, data.as_ptr(), data.len()) }
    })
    .unwrap_or(false)
}
