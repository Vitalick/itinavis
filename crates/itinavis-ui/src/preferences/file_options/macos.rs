use super::*;

pub(crate) struct Native;
impl FileOptions for Native {
    const INITIAL_DESIGN: FileDesign = FileDesign::Finder;
    const DRIVE_ID: &'static str = "drives.format.id";
    const DRIVE_ID_NAME: &'static str = "drives.format.id_name";
    const MENU_TITLE: &'static str = "settings.context_menu.mac_title";
    const MENU_CHOICES: [(&'static str, bool); 2] = [
        ("settings.context_menu.app", false),
        ("settings.context_menu.macos", true),
    ];
    const MENU_HINT: &'static str = "settings.context_menu.mac_hint";
}
