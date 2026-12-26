use super::*;

pub(super) struct Native;

impl WindowHit for Native {
    fn client_origin(win: &Window) -> Point<Pixels> {
        let mut origin = win.bounds().origin;
        origin.y += win.bounds().size.height - win.viewport_size().height;
        origin
    }
}
