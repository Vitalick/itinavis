//! Translate named terminal keys and the user's intent to log output only.
//! Do not retain arbitrary command text, imported paths or log templates.
use super::{Emulation, Node, Preferences, Report, field};
use crate::wire::{Keymap, Logging};

const KEYS: &[&str] = &[
    "backspace",
    "delete",
    "insert",
    "home",
    "end",
    "pageup",
    "pagedown",
    "up",
    "down",
    "left",
    "right",
    "tab",
    "escape",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
];

fn named_key(name: &str) -> Option<&'static str> {
    let name = name.trim();
    let name = match name {
        "VK_BACK" => "backspace",
        "VK_PRIOR" => "pageup",
        "VK_NEXT" => "pagedown",
        _ => name.strip_prefix("VK_").unwrap_or(name),
    };
    KEYS.iter().copied().find(|k| k.eq_ignore_ascii_case(name))
}

fn binding(line: &str) -> Option<(&'static str, &'static str)> {
    if line.len() > 96 || line.chars().any(|c| c.is_control() && c != '\t') {
        return None;
    }
    let (from, to) = if let Some(pair) = line.split_once('=').or_else(|| line.split_once('|')) {
        pair
    } else {
        // The N column denotes an unmodified key. Never reinterpret Ctrl,
        // Shift, Alt or extended-key mappings as unmodified shortcuts.
        let mut words = line.split_ascii_whitespace();
        let (Some("N"), Some(key), Some(action), None) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            return None;
        };
        (key, action)
    };
    let target = match to.trim() {
        "BS" | r#""\010""# => "BS",
        "DEL" | r#""\177""# => "DEL",
        "VT_CURSOR_UP" => "up",
        "VT_CURSOR_DOWN" => "down",
        "VT_CURSOR_LEFT" => "left",
        "VT_CURSOR_RIGHT" => "right",
        "VT_PF1" => "f1",
        "VT_PF2" => "f2",
        "VT_PF3" => "f3",
        "VT_PF4" => "f4",
        key => named_key(key)?,
    };
    Some((named_key(from)?, target))
}

pub(super) fn apply(node: Node<'_, '_>, prefs: &mut Preferences, report: &mut Report) {
    let get = |name| field(node, "dword", name);
    let mut keys = Keymap::default();
    if let Some(name) = field(node, "string", "Keymap Name") {
        keys.layout = Emulation::ALL
            .into_iter()
            .find(|m| m.term().eq_ignore_ascii_case(name));
        if keys.layout.is_some() {
            report.review.remove("Keymap Name");
        }
    }
    for (flag, name, code) in [
        ("Map Backspace", "backspace", "DEL"),
        ("Map Delete", "delete", "DEL"),
    ] {
        if let Some(v @ ("1" | "0")) = get(flag) {
            if v == "1" {
                keys.bindings.insert(name.into(), code.into());
            }
            report.review.remove(flag);
        }
    }
    if get("Use Alternate Keyboard") == Some("0") {
        report.review.remove("Use Alternate Keyboard");
    }
    for table in node
        .children()
        .filter(|n| n.has_tag_name("array") && n.attribute("name") == Some("Keymap v5"))
    {
        let mut complete = true;
        for row in table.children().filter(|n| n.is_element()) {
            if row.has_tag_name("string")
                && let Some((from, to)) = row.text().and_then(binding)
                && !keys.bindings.contains_key(from)
            {
                keys.bindings.insert(from.into(), to.into());
            } else {
                complete = false;
            }
        }
        if complete {
            report.review.remove("Keymap v5");
        }
    }
    if keys.layout.is_some() || !keys.bindings.is_empty() {
        prefs.keymap = Some(keys);
    }

    prefs.logging = match (get("Start Log Upon Connect"), get("Raw Log")) {
        (Some("0"), _) => Some(Logging::Off),
        (Some("1"), None | Some("0")) => Some(Logging::Text),
        (Some("1"), Some("1")) => Some(Logging::Raw),
        _ => None,
    };
    if prefs.logging.is_some() {
        report.review.remove("Start Log Upon Connect");
        if prefs.logging != Some(Logging::Off) || get("Raw Log") == Some("0") {
            report.review.remove("Raw Log");
        }
    }
}
