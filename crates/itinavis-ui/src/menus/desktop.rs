use super::{AltSnapshot, Item, Window};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(super) use macos::NativeMenu;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::NativeMenu;
#[cfg(not(any(windows, target_os = "macos")))]
mod linux;
#[cfg(not(any(windows, target_os = "macos")))]
pub(super) use linux::NativeMenu;

pub(super) trait DesktopMenu {
    fn bind_context_menu_key(_cx: &mut gpui_kit::App) {}

    fn sample_alt() -> AltSnapshot {
        AltSnapshot::default()
    }

    fn shortcut(_item: Item) -> Option<&'static str> {
        None
    }

    fn server_title_bar(_win: &Window) -> bool {
        false
    }
}
