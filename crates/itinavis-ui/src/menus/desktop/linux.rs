use super::*;

pub(in crate::menus) struct NativeMenu;
impl DesktopMenu for NativeMenu {
    fn server_title_bar(win: &Window) -> bool {
        matches!(win.window_decorations(), gpui_kit::Decorations::Server)
    }
}
