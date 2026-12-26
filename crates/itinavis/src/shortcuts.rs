//! Bindings and captions share the same platform policy. Raw terminal input
//! has its own encoder and never passes through this translation.
mod macos;
pub use macos::mac_binding;

#[cfg(target_os = "macos")]
use macos::Mac as Native;
#[cfg(not(target_os = "macos"))]
mod standard;
#[cfg(not(target_os = "macos"))]
use standard::Standard as Native;

trait ShortcutLabels {
    fn caption(keys: &str) -> String;
    fn inline(text: String) -> String;
}

/// Display one shortcut, or multiple alternatives separated by a slash.
pub fn shortcut(keys: &str) -> String {
    Native::caption(keys)
}

pub(super) fn inline(text: String) -> String {
    Native::inline(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mac_keycaps_follow_bindings_and_leave_quit_available() {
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
            ("Shift+Delete", "cmd-alt-backspace", "⌥⌘⌫"),
            ("Ctrl+Tab", "cmd-tab", "⌘⇥"),
            ("Ctrl+Shift+Tab", "cmd-shift-tab", "⇧⌘⇥"),
        ] {
            assert_eq!(
                mac_binding(&caption.to_ascii_lowercase().replace('+', "-")),
                binding
            );
            assert_eq!(macos::Mac::caption(caption), symbols);
        }
        assert_eq!(macos::Mac::caption("Alt+F1 / Alt+F2"), "⌥F1 / ⌥F2");
        assert_eq!(macos::Mac::caption("Ctrl++ / Ctrl+="), "⌘+ / ⌘=");
        assert_eq!(macos::Mac::caption("Ctrl+-"), "⌘-");
        assert_eq!(macos::Mac::caption("F2"), "F2");
        assert_eq!(macos::Mac::caption(""), "");
    }
}
