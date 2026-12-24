use super::{Window, WindowMode};

// GPUI already applies the requested mode on Linux and macOS.
impl WindowMode for Window {
    fn minimized(&self) -> bool {
        false
    }

    fn launcher_forces_normal_window() -> bool {
        false
    }
}
