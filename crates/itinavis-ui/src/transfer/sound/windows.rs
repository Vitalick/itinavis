use super::{NotificationSound, Platform};

impl NotificationSound for Platform {
    fn signal() {
        // SAFETY: this asks Windows to play a standard system notification sound.
        unsafe {
            windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0);
        }
    }
}
