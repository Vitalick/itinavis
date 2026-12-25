use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::{
        shape::{ConnectionExt as _, GetRectanglesReply, SK, SO},
        xproto::{ClipOrdering, ConfigureWindowAux, ConnectionExt},
    },
    rust_connection::RustConnection,
};

fn xid(win: &Window) -> Option<u32> {
    match HasWindowHandle::window_handle(win).ok()?.as_raw() {
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok(),
        _ => None,
    }
}

#[cfg(test)]
pub(in crate::tabs) struct PointerGrab {
    id: u32,
    // Closing this test-only connection releases the grab.
    _owner: RustConnection,
}

#[cfg(test)]
impl PointerGrab {
    fn grab(c: &RustConnection, id: u32) -> x11rb::protocol::xproto::GrabStatus {
        use x11rb::protocol::xproto::{EventMask, GrabMode};
        c.grab_pointer(
            false,
            id,
            EventMask::BUTTON_RELEASE,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            x11rb::CURRENT_TIME,
        )
        .unwrap()
        .reply()
        .unwrap()
        .status
    }

    pub(in crate::tabs) fn start(win: &Window) -> Self {
        let id = xid(win).unwrap();
        let (owner, _) = x11rb::connect(None).unwrap();
        assert_eq!(
            Self::grab(&owner, id),
            x11rb::protocol::xproto::GrabStatus::SUCCESS
        );
        Self { id, _owner: owner }
    }

    #[track_caller]
    pub(in crate::tabs) fn assert_concealed(&self, concealed: bool) {
        use x11rb::protocol::xproto::{GrabStatus, MapState};
        let (probe, _) = x11rb::connect(None).unwrap();
        let attrs = probe
            .get_window_attributes(self.id)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(attrs.map_state, MapState::VIEWABLE);
        assert_eq!(Self::grab(&probe, self.id), GrabStatus::ALREADY_GRABBED);
        let shape = probe
            .shape_get_rectangles(self.id, SK::BOUNDING)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(shape.rectangles.is_empty(), concealed);
    }
}

// Reuse the connection on the UI thread, including hit tests during a drag.
fn with_x11<T>(f: impl FnOnce(&RustConnection, u32) -> Option<T>) -> Option<T> {
    thread_local! {
        static X11: Option<(RustConnection, usize)> = x11rb::connect(None).ok();
    }
    X11.with(|x11| {
        let (c, screen) = x11.as_ref()?;
        f(c, c.setup().roots[*screen].root)
    })
}

enum Shape {
    Default,
    Custom(GetRectanglesReply),
}

impl Shape {
    fn conceal(id: u32) -> Option<Self> {
        with_x11(|c, _| {
            let extents = c.shape_query_extents(id).ok()?.reply().ok()?;
            let saved = if extents.bounding_shaped {
                Self::Custom(
                    c.shape_get_rectangles(id, SK::BOUNDING)
                        .ok()?
                        .reply()
                        .ok()?,
                )
            } else {
                Self::Default
            };
            // Unmapping loses the pointer grab. An empty bounding shape works
            // even without a compositor and leaves the window mapped.
            c.shape_rectangles(SO::SET, SK::BOUNDING, ClipOrdering::UNSORTED, id, 0, 0, &[])
                .ok()?
                .check()
                .ok()?;
            Some(saved)
        })
    }

    fn restore(&self, id: u32) -> Option<()> {
        with_x11(|c, _| {
            match self {
                Self::Default => c.shape_mask(SO::SET, SK::BOUNDING, id, 0, 0, x11rb::NONE),
                Self::Custom(r) => {
                    c.shape_rectangles(SO::SET, SK::BOUNDING, r.ordering, id, 0, 0, &r.rectangles)
                }
            }
            .ok()?
            .check()
            .ok()
        })
    }
}

#[derive(Default)]
pub(super) struct Desktop {
    source: Option<u32>,
    saved_shape: Option<Shape>,
}

impl WindowMotion for Desktop {
    fn for_drag(win: &Window) -> Self {
        Self {
            source: xid(win),
            saved_shape: None,
        }
    }

    fn set_over_target(&mut self, over: bool) {
        let Some(id) = self.source else { return };
        if let Some(shape) = &self.saved_shape {
            if !over && shape.restore(id).is_some() {
                self.saved_shape = None;
            }
        } else if over {
            self.saved_shape = Shape::conceal(id);
        }
    }

    fn window_stack(win: &Window, cx: &mut App) -> Vec<AnyWindowHandle> {
        let stack = cx.window_stack().unwrap_or_default();
        if !stack.is_empty() || xid(win).is_none() {
            return stack;
        }
        // Without an EWMH window manager (e.g. Xvfb), the clients are direct
        // children of the root. QueryTree lists them bottom to top.
        let Some(children) =
            with_x11(|c, root| Some(c.query_tree(root).ok()?.reply().ok()?.children))
        else {
            return stack;
        };
        let windows: BTreeMap<_, _> = cx
            .windows()
            .into_iter()
            .filter(|&h| h != win.window_handle())
            .filter_map(|h| {
                let id = h.update(cx, |_, other, _| xid(other)).ok()??;
                Some((id, h))
            })
            .collect();
        children
            .iter()
            .rev()
            .filter_map(|id| windows.get(id).copied())
            .collect()
    }

    fn place(&self, win: &Window, origin: Point<Pixels>) {
        let Some(id) = xid(win) else { return };
        let physical = |d: Pixels| (f32::from(d) * win.scale_factor()).round() as i32;
        let config = ConfigureWindowAux::new()
            .x(physical(origin.x))
            .y(physical(origin.y));
        with_x11(|c, _| {
            c.configure_window(id, &config).ok()?.ignore_error();
            c.flush().ok()
        });
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.set_over_target(false);
    }
}
