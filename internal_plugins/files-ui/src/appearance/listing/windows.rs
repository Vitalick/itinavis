use super::*;

pub(super) struct Native;

impl Listing for Native {
    const HAS_ATTRIBUTES: bool = true;

    fn matches_folder_icon(rule: &str, path: &Path) -> bool {
        path.to_string_lossy().to_lowercase() == rule.to_lowercase()
    }
}
