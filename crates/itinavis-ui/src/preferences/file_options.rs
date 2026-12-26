use itinavis_files_ui::FileDesign;

#[cfg(not(any(windows, target_os = "macos")))]
mod linux;
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) use linux::Native;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::Native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::Native;

pub(crate) trait FileOptions {
    const INITIAL_DESIGN: FileDesign;
    const SHOW_ATTRIBUTE_FILTERS: bool = false;
    const DRIVE_ID: &'static str = "drives.format.let";
    const DRIVE_ID_NAME: &'static str = "drives.format.let_name";
    const MENU_TITLE: &'static str = "settings.context_menu.title";
    const MENU_CHOICES: [(&'static str, bool); 2] = [
        ("settings.context_menu.shell", true),
        ("settings.context_menu.app", false),
    ];
    const MENU_HINT: &'static str;
}

pub(crate) fn initial_design() -> FileDesign {
    Native::INITIAL_DESIGN
}

#[test]
fn context_menu_choices_cover_both_settings() {
    let [first, second] = Native::MENU_CHOICES;
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
}
