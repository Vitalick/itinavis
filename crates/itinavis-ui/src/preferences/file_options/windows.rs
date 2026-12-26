use super::*;

pub(crate) struct Native;
impl FileOptions for Native {
    const INITIAL_DESIGN: FileDesign = FileDesign::Explorer;
    const SHOW_ATTRIBUTE_FILTERS: bool = true;
    const MENU_HINT: &'static str = "settings.context_menu.hint";
}
