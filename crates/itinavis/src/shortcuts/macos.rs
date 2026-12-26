use std::borrow::Cow;

#[cfg(any(test, target_os = "macos"))]
pub(super) struct Mac;

#[cfg(any(test, target_os = "macos"))]
impl super::ShortcutLabels for Mac {
    fn inline(text: String) -> String {
        if text.contains('+') {
            // Inline prose only. Structured keycaps use shortcut() for chords
            // whose macOS binding differs from the original key.
            text.replace("Ctrl+Shift+", "⇧⌘")
                .replace("Ctrl+", "⌘")
                .replace("Alt+", "⌥")
                .replace("Shift+", "⇧")
        } else {
            text
        }
    }

    fn caption(keys: &str) -> String {
        keys.split('/')
            .map(|key| {
                let key = key.trim();
                // The final plus or minus is a key, not another separator.
                match key {
                    "Ctrl++" => return "⌘+".to_owned(),
                    "Ctrl+-" => return "⌘-".to_owned(),
                    _ => {}
                }
                let lower = key.to_ascii_lowercase().replace('+', "-");
                let mapped = mac_binding(&lower);
                let mut parts = mapped.split('-').collect::<Vec<_>>();
                let last = parts.pop().unwrap_or_default();
                let mut result = String::new();
                for (name, symbol) in [("ctrl", '⌃'), ("alt", '⌥'), ("shift", '⇧'), ("cmd", '⌘')]
                {
                    if parts.contains(&name) {
                        result.push(symbol);
                    }
                }
                let printed = match last {
                    "enter" | "return" => "↩",
                    "backspace" => "⌫",
                    "delete" => "⌦",
                    "tab" => "⇥",
                    "escape" | "esc" => "⎋",
                    "space" => "Space",
                    "alt" => "⌥",
                    "ctrl" => "⌃",
                    "shift" => "⇧",
                    "left" => "←",
                    "right" => "→",
                    "up" => "↑",
                    "down" => "↓",
                    _ if parts.is_empty() => key,
                    _ => {
                        result.push_str(&last.to_ascii_uppercase());
                        return result;
                    }
                };
                result.push_str(printed);
                result
            })
            .collect::<Vec<_>>()
            .join(" / ")
    }
}

/// Keep the usual Mac shortcuts for quitting, minimizing and switching apps.
pub fn mac_binding(key: &str) -> Cow<'_, str> {
    match key {
        "shift-delete" => "cmd-alt-backspace".into(),
        "ctrl-q" => "cmd-y".into(),
        "ctrl-m" => "cmd-shift-r".into(),
        "ctrl-alt-n" => "cmd-n".into(),
        "ctrl-n" => "cmd-alt-s".into(),
        "ctrl-alt-t" => "cmd-shift-t".into(),
        "ctrl-shift-t" => "cmd-alt-t".into(),
        "ctrl-tab" | "ctrl-shift-tab" => key.into(),
        _ => match key.strip_prefix("ctrl-") {
            Some(suffix) => format!("cmd-{suffix}").into(),
            None => key.into(),
        },
    }
}
