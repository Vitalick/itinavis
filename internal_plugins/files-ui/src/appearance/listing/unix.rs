use super::*;

pub(super) struct Native;

impl Listing for Native {
    const HAS_ATTRIBUTES: bool = false;

    fn matches_folder_icon(_: &str, _: &Path) -> bool {
        false
    }
}
