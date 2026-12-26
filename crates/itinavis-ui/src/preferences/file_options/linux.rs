use super::*;

pub(crate) struct Native;
impl FileOptions for Native {
    const INITIAL_DESIGN: FileDesign = FileDesign::Places;
    const MENU_HINT: &'static str = "settings.context_menu.linux_hint";
}
