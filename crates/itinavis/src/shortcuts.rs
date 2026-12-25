//! Bindings and captions share the same platform policy. Raw terminal input
//! has its own encoder and never passes through this translation.
use std::borrow::Cow;

/// Keep the usual Mac shortcuts for quitting, minimizing and switching apps.
pub fn mac_binding(key: &str) -> Cow<'_, str> {
    match key {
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

/// Display one shortcut, or multiple alternatives separated by a slash.
pub fn shortcut(keys: &str) -> String {
    if cfg!(target_os = "macos") {
        mac_caption(keys)
    } else {
        keys.to_owned()
    }
}

fn mac_caption(keys: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mac_keycaps_follow_bindings_and_leave_app_switching_and_quit_available() {
        for (caption, binding, symbols) in [
            ("Enter", "enter", "↩"),
            ("Return", "return", "↩"),
            ("Ctrl+Enter", "cmd-enter", "⌘↩"),
            ("Shift+Enter", "shift-enter", "⇧↩"),
            ("Ctrl+Shift+Enter", "cmd-shift-enter", "⇧⌘↩"),
            ("Ctrl+C", "cmd-c", "⌘C"),
            ("Ctrl+Alt+L", "cmd-alt-l", "⌥⌘L"),
            ("Ctrl+Shift+F", "cmd-shift-f", "⇧⌘F"),
            ("Ctrl+,", "cmd-,", "⌘,"),
            ("Alt+Enter", "alt-enter", "⌥↩"),
            ("Ctrl+Q", "cmd-y", "⌘Y"),
            ("Ctrl+M", "cmd-shift-r", "⇧⌘R"),
            ("Ctrl+Shift+.", "cmd-shift-.", "⇧⌘."),
            ("Ctrl+N", "cmd-alt-s", "⌥⌘S"),
            ("Ctrl+Alt+N", "cmd-n", "⌘N"),
            ("Ctrl+Alt+T", "cmd-shift-t", "⇧⌘T"),
            ("Ctrl+Shift+T", "cmd-alt-t", "⌥⌘T"),
            ("Ctrl+Shift+Tab", "ctrl-shift-tab", "⌃⇧⇥"),
        ] {
            assert_eq!(
                mac_binding(&caption.to_ascii_lowercase().replace('+', "-")),
                binding
            );
            assert_eq!(mac_caption(caption), symbols);
        }
        assert_eq!(mac_caption("Alt+F1 / Alt+F2"), "⌥F1 / ⌥F2");
        assert_eq!(mac_caption("Ctrl++ / Ctrl+="), "⌘+ / ⌘=");
        assert_eq!(mac_caption("Ctrl+-"), "⌘-");
        assert_eq!(mac_caption("F2"), "F2");
        assert_eq!(mac_caption(""), "");
    }
}
