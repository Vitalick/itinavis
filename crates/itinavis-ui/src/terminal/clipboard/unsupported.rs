pub(super) struct Platform;
impl super::StyledClipboard for Platform {
    const AVAILABLE: bool = false;
    const COPY_SHORTCUT: &'static str = "Ctrl+Shift+C";
    const PASTE_SHORTCUT: &'static str = "Ctrl+Shift+V";
    fn write(_text: &str, _html: &str) -> bool {
        false
    }
}
