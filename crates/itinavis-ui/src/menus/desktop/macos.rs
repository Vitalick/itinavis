use super::*;

pub(in crate::menus) struct NativeMenu;
impl DesktopMenu for NativeMenu {
    fn shortcut(item: Item) -> Option<&'static str> {
        (item == Item::Hidden).then_some("Ctrl+Shift+.")
    }
}
