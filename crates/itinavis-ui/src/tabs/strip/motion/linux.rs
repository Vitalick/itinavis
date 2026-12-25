use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ConfigureWindowAux, ConnectionExt},
    rust_connection::RustConnection,
};

#[derive(Default)]
pub(super) struct Desktop(std::cell::OnceCell<Option<RustConnection>>);

impl WindowMotion for Desktop {
    fn place(&self, win: &Window, origin: Point<Pixels>) {
        let id = match HasWindowHandle::window_handle(win).map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Xcb(h)) => h.window.get(),
            Ok(RawWindowHandle::Xlib(h)) => match u32::try_from(h.window) {
                Ok(id) => id,
                Err(_) => return,
            },
            _ => return,
        };
        let Some(connection) = self
            .0
            .get_or_init(|| x11rb::connect(None).ok().map(|(c, _)| c))
        else {
            return;
        };
        let physical = |d: Pixels| (f32::from(d) * win.scale_factor()).round() as i32;
        let config = ConfigureWindowAux::new()
            .x(physical(origin.x))
            .y(physical(origin.y));
        if let Ok(cookie) = connection.configure_window(id, &config) {
            cookie.ignore_error();
            let _ = connection.flush();
        }
    }
}
