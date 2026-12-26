use super::ShortcutLabels;

pub(super) struct Standard;

impl ShortcutLabels for Standard {
    fn inline(text: String) -> String {
        text
    }

    fn caption(keys: &str) -> String {
        keys.to_owned()
    }
}
