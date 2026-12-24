use super::{Window, WindowAttention};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{properties::WmHints, rust_connection::RustConnection};

pub(super) struct Request {
    connection: RustConnection,
    id: u32,
}

impl Request {
    fn set_urgent(&self, urgent: bool) -> Option<()> {
        // Preserve the window manager's input model, icon and group, including
        // changes made while the question was open.
        let mut hints = WmHints::get(&self.connection, self.id)
            .ok()?
            .reply()
            .ok()?
            .unwrap_or_default();
        if hints.urgent == urgent {
            return None;
        }
        hints.urgent = urgent;
        hints.set(&self.connection, self.id).ok()?.check().ok()
    }
}

impl WindowAttention for Request {
    fn request(window: &Window) -> Option<Self> {
        let id = match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Xcb(handle) => handle.window.get(),
            RawWindowHandle::Xlib(handle) => handle.window.try_into().ok()?,
            _ => return None,
        };
        let (connection, _) = x11rb::connect(None).ok()?;
        let request = Self { connection, id };
        request.set_urgent(true)?;
        Some(request)
    }

    fn clear(self, _: &Window) {
        let _ = self.set_urgent(false);
    }
}
