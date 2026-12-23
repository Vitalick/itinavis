pub(super) struct Platform;
impl super::StyledClipboard for Platform {
    const AVAILABLE: bool = false;
    fn write(_text: &str, _html: &str) -> bool {
        false
    }
}
