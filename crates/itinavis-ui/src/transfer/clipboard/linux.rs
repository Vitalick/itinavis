//! GPUI's X11 target discards the source action, acknowledges every position
//! and finishes the drop before submitting it. Register an Xdnd proxy for
//! this window so the source can display the actual decision at each step.
use super::{
    target::{FileTarget, Selection},
    *,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::os::fd::AsFd;
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xproto::{
            Atom, AtomEnum, ClientMessageEvent, ConnectionExt, CreateWindowAux, EventMask,
            KeyButMask, PropMode, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndProxy, XdndAware, XdndEnter, XdndPosition, XdndLeave, XdndDrop,
        XdndStatus, XdndFinished, XdndSelection, XdndTypeList, XdndActionList,
        XdndActionCopy, XdndActionMove, XdndActionLink, UriList: b"text/uri-list",
    }
}

pub(super) fn install(win: &Window, cx: &Context<Workspace>) -> io::Result<Option<()>> {
    let Ok(handle) = HasWindowHandle::window_handle(win) else {
        return Ok(None);
    };
    let window = match handle.as_raw() {
        RawWindowHandle::Xcb(h) => h.window.get(),
        RawWindowHandle::Xlib(h) => u32::try_from(h.window).map_err(io::Error::other)?,
        _ => return Ok(None),
    };
    let target = FileTarget::new(win.to_async(cx), cx.weak_entity());
    let mut proxy = Proxy::new(window, target)?;
    let socket =
        async_io::Async::new_nonblocking(proxy.connection.stream().as_fd().try_clone_to_owned()?)?;
    cx.spawn(async move |_, _| {
        loop {
            match proxy.connection.poll_for_event() {
                Ok(Some(Event::DestroyNotify(_))) | Err(_) => break,
                Ok(Some(event)) => proxy.handle(event),
                Ok(None) => {
                    if socket.readable().await.is_err() {
                        break;
                    }
                }
            }
        }
    })
    .detach();
    Ok(Some(()))
}

struct Proxy {
    connection: RustConnection,
    atoms: Atoms,
    window: u32,
    proxy: u32,
    target: FileTarget,
    source: u32,
    position: Option<DropPosition>,
    files: Option<Selection>,
}

// XdndDrop carries no coordinates or keys. A key change sends a fresh
// XdndPosition even over the same pixel. Never sample after mouse-up, when
// the modifier may already have been released and the pointer moved away.
struct DropPosition {
    x: i16,
    y: i16,
    time: u32,
    action: Option<FileDropAction>,
}

impl Proxy {
    fn new(window: u32, target: FileTarget) -> io::Result<Self> {
        let (connection, _) = x11rb::connect(None).map_err(io::Error::other)?;
        let atoms = Atoms::new(&connection)
            .map_err(io::Error::other)?
            .reply()
            .map_err(io::Error::other)?;
        let proxy = connection.generate_id().map_err(io::Error::other)?;
        // An unmapped child receives client messages only. The server destroys
        // it with its parent, waking the event task without an idle timer.
        connection
            .create_window(
                0,
                proxy,
                window,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                0,
                &CreateWindowAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
            )
            .map_err(io::Error::other)?
            .check()
            .map_err(io::Error::other)?;
        connection
            .change_property32(
                PropMode::REPLACE,
                proxy,
                atoms.XdndAware,
                AtomEnum::ATOM,
                &[5],
            )
            .map_err(io::Error::other)?
            .check()
            .map_err(io::Error::other)?;
        for id in [proxy, window] {
            connection
                .change_property32(
                    PropMode::REPLACE,
                    id,
                    atoms.XdndProxy,
                    AtomEnum::WINDOW,
                    &[proxy],
                )
                .map_err(io::Error::other)?
                .check()
                .map_err(io::Error::other)?;
        }
        Ok(Self {
            connection,
            atoms,
            window,
            proxy,
            target,
            source: 0,
            position: None,
            files: None,
        })
    }

    fn handle(&mut self, event: Event) {
        let a = self.atoms;
        match event {
            Event::ClientMessage(e)
                if e.format == 32 && (e.window == self.window || e.window == self.proxy) =>
            {
                let [source, flags, first, time, preferred] = e.data.as_data32();
                if e.type_ == a.XdndEnter {
                    self.leave();
                    let supports_files = if flags & 1 == 0 {
                        [first, time, preferred].contains(&a.UriList)
                    } else {
                        self.offered(source, a.XdndTypeList, a.UriList) == Some(true)
                    };
                    if supports_files && source != 0 {
                        self.source = source;
                    }
                } else if e.type_ == a.XdndLeave && source == self.source {
                    self.leave();
                } else if e.type_ == a.XdndPosition {
                    if source == 0 || source != self.source {
                        self.reply(source, false, None);
                        return;
                    }
                    self.position = self.position(time, preferred);
                    if self.position.is_none() {
                        self.reply(source, false, None);
                        return;
                    }
                    if self.files.is_none() {
                        // Wait for SelectionNotify before accepting any drop.
                        // Xdnd sources wait for status before their next position.
                        if let Ok(cookie) = self.connection.convert_selection(
                            self.proxy,
                            a.XdndSelection,
                            a.UriList,
                            a.UriList,
                            time,
                        ) {
                            cookie.ignore_error();
                            let _ = self.connection.flush();
                        }
                    } else {
                        self.reply(source, false, self.dispatch(false));
                    }
                } else if e.type_ == a.XdndDrop {
                    let action = if source != 0 && source == self.source {
                        let action = self.dispatch(true);
                        self.files = None;
                        self.position = None;
                        self.source = 0;
                        action
                    } else {
                        None
                    };
                    self.reply(source, true, action);
                }
            }
            Event::SelectionNotify(e)
                if e.selection == a.XdndSelection
                    && e.requestor == self.proxy
                    && e.target == a.UriList
                    && self.files.is_none()
                    && self.position.as_ref().is_some_and(|p| p.time == e.time) =>
            {
                self.files = (e.property == a.UriList)
                    .then(|| self.read_selection())
                    .flatten();
                self.reply(self.source, false, self.dispatch(false));
            }
            _ => {}
        }
    }

    fn leave(&mut self) {
        if self.files.take().is_some() {
            self.target.leave();
        }
        self.source = 0;
        self.position = None;
    }

    fn read_selection(&self) -> Option<Selection> {
        let uri = self.atoms.UriList;
        let reply = self
            .connection
            .get_property(true, self.proxy, uri, uri, 0, 4 * 1024 * 1024)
            .ok()?
            .reply()
            .ok()?;
        // Never start a partial transfer for an oversized or mixed selection.
        if reply.bytes_after != 0 || reply.format != 8 {
            return None;
        }
        parse_paths(&reply.value).map(Selection::new)
    }

    fn offered(&self, source: u32, property: Atom, value: Atom) -> Option<bool> {
        let reply = self
            .connection
            .get_property(false, source, property, AtomEnum::ATOM, 0, 1024)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32()?.any(|atom| atom == value))
    }

    fn effect(&self, action: FileDropAction) -> Atom {
        match action {
            FileDropAction::Copy => self.atoms.XdndActionCopy,
            FileDropAction::Move => self.atoms.XdndActionMove,
            FileDropAction::Link => self.atoms.XdndActionLink,
        }
    }

    fn position(&self, time: u32, preferred: Atom) -> Option<DropPosition> {
        let pointer = self
            .connection
            .query_pointer(self.window)
            .ok()?
            .reply()
            .ok()?;
        let keys = Modifiers {
            control: pointer.mask.contains(KeyButMask::CONTROL),
            shift: pointer.mask.contains(KeyButMask::SHIFT),
            ..Default::default()
        };
        let action = FileDropAction::requested(keys, false, FileDropAction::Copy);
        let effect = self.effect(action);
        // XdndActionList is optional. With no list only the source's
        // XdndPosition action is known to be available.
        let allowed = self
            .offered(self.source, self.atoms.XdndActionList, effect)
            .unwrap_or(preferred == effect);
        Some(DropPosition {
            x: pointer.win_x,
            y: pointer.win_y,
            time,
            action: allowed.then_some(action),
        })
    }

    fn dispatch(&self, submit: bool) -> Option<FileDropAction> {
        let files = self.files.as_ref()?;
        let position = self.position.as_ref()?;
        self.target.dispatch(
            files,
            |win| {
                let scale = win.scale_factor();
                point(px(position.x as f32 / scale), px(position.y as f32 / scale))
            },
            submit,
            |_, _| position.action,
        )
    }

    fn reply(&self, source: u32, finished: bool, action: Option<FileDropAction>) {
        let (kind, data) = if finished {
            // We have only opened a review. Never send DELETE or report a
            // completed move, even if the user later confirms the operation.
            let effect = action
                .filter(|a| *a != FileDropAction::Move)
                .map_or(0, |a| self.effect(a));
            (
                self.atoms.XdndFinished,
                [self.window, u32::from(effect != 0), effect, 0, 0],
            )
        } else {
            let effect = action.map_or(0, |a| self.effect(a));
            (
                self.atoms.XdndStatus,
                [self.window, 2 | u32::from(effect != 0), 0, 0, effect],
            )
        };
        let event = ClientMessageEvent::new(32, source, kind, data);
        if let Ok(cookie) = self
            .connection
            .send_event(false, source, EventMask::NO_EVENT, event)
        {
            cookie.ignore_error();
            let _ = self.connection.flush();
        }
    }
}

fn parse_paths(data: &[u8]) -> Option<ExternalPaths> {
    let mut paths = ExternalPaths(Default::default());
    for line in std::str::from_utf8(data).ok()?.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let url = url::Url::parse(line).ok()?;
        if url.scheme() != "file" {
            return None;
        }
        let path = url.to_file_path().ok()?;
        path.parent()?;
        paths.0.push(path);
    }
    (!paths.paths().is_empty()).then_some(paths)
}

#[cfg(test)]
mod tests {
    use super::parse_paths;
    use std::path::PathBuf;

    #[test]
    fn file_drag_xdnd_never_accepts_a_partial_or_nonlocal_selection() {
        let paths =
            parse_paths(b"# selection\r\nfile:///tmp/a%20b\r\nfile:///tmp/c%23d\r\n").unwrap();
        assert_eq!(
            paths.paths(),
            [PathBuf::from("/tmp/a b"), PathBuf::from("/tmp/c#d")]
        );
        for invalid in [
            "",
            "file:///",
            "file://remote/tmp/a",
            "file:///tmp/a\nhttps://host/name",
            "relative",
        ] {
            assert!(parse_paths(invalid.as_bytes()).is_none(), "{invalid:?}");
        }
    }
}
