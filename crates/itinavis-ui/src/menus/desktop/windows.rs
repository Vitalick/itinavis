use super::*;

#[cfg(test)]
mod context_test;

pub(in crate::menus) struct NativeMenu;
impl DesktopMenu for NativeMenu {
    fn shortcut(item: Item) -> Option<&'static str> {
        match item {
            Item::CloseWindow => Some("Alt+F4"),
            Item::Hidden => Some("Ctrl+Shift+."),
            _ => None,
        }
    }

    fn sample_alt() -> AltSnapshot {
        use windows_sys::Win32::{
            System::{
                DataExchange::{GetClipboardSequenceNumber, IsClipboardFormatAvailable},
                Ole::{CF_BITMAP, CF_DIB, CF_DIBV5},
            },
            UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SNAPSHOT},
        };
        // SAFETY: these queries take only system-defined numeric IDs.
        unsafe {
            AltSnapshot {
                print_screen: GetAsyncKeyState(i32::from(VK_SNAPSHOT)),
                sequence: GetClipboardSequenceNumber(),
                image: [CF_BITMAP, CF_DIB, CF_DIBV5]
                    .into_iter()
                    .any(|format| IsClipboardFormatAvailable(u32::from(format)) != 0),
            }
        }
    }
}
