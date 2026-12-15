use super::*;
use std::io;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct WindowPlacement {
    monitor: Option<String>,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    maximized: bool,
}

impl WindowPlacement {
    pub(crate) fn capture(win: &Window, cx: &App) -> Option<Self> {
        let state = win.window_bounds();
        let bounds = state.get_bounds();
        // Windows reports iconic windows far outside the desktop.
        if bounds.size.width < px(100.)
            || bounds.size.height < px(100.)
            || bounds.origin.x <= px(-30000.)
            || bounds.origin.y <= px(-30000.)
        {
            return None;
        }
        let monitor = win.display(cx)?;
        let offset = bounds.origin - monitor.visible_bounds().origin;
        Some(Self {
            monitor: monitor.uuid().ok().map(|id| id.to_string()),
            left: offset.x.into(),
            top: offset.y.into(),
            width: bounds.size.width.into(),
            height: bounds.size.height.into(),
            maximized: !matches!(state, WindowBounds::Windowed(_)) || win.is_maximized(),
        })
    }

    fn clamp(&self, screen: Bounds<Pixels>) -> WindowBounds {
        let width = px(self.width).max(px(760.)).min(screen.size.width);
        let height = px(self.height).max(px(480.)).min(screen.size.height);
        let x = screen.origin.x + px(self.left).max(px(0.)).min(screen.size.width - width);
        let y = screen.origin.y + px(self.top).max(px(0.)).min(screen.size.height - height);
        let rect = Bounds::new(point(x, y), size(width, height));
        if self.maximized {
            WindowBounds::Maximized(rect)
        } else {
            WindowBounds::Windowed(rect)
        }
    }

    pub(super) fn bounds(&self, cx: &App) -> Option<(WindowBounds, DisplayId)> {
        let monitor = self
            .monitor
            .as_ref()
            .and_then(|id| {
                cx.displays()
                    .into_iter()
                    .find(|screen| screen.uuid().is_ok_and(|uuid| uuid.to_string() == *id))
            })
            .or_else(|| cx.primary_display())?;
        Some((self.clamp(monitor.visible_bounds()), monitor.id()))
    }
}

pub(crate) fn initial_bounds(cx: &App) -> WindowBounds {
    if Settings::read().restore_layout
        && let Some(place) = read_layout().and_then(|s| s.placement)
        && let Some((bounds, _)) = place.bounds(cx)
    {
        return bounds;
    }
    WindowBounds::Windowed(Bounds::centered(None, size(px(1060.), px(700.)), cx))
}

fn decode(bytes: &[u8]) -> io::Result<SavedLayout> {
    let mut layout: SavedLayout = serde_json::from_slice(bytes)?;
    if layout.version != 1 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    if !layout.valid()
        || layout.others.len() > 63
        || layout
            .others
            .iter()
            .any(|w| !w.valid() || w.version != 1 || !w.others.is_empty())
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // Validate the full snapshot first, so a malformed split still triggers
    // recovery from the backup instead of being mistaken for a blank window.
    let others = std::mem::take(&mut layout.others);
    Ok(layout.with_desktop_windows(others.into_iter()))
}

pub(super) fn read_layout() -> Option<SavedLayout> {
    let path = settings::config_file("workspace.json").ok()?;
    match std::fs::read(&path).and_then(|b| decode(&b)) {
        Ok(saved) => Some(saved),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof | io::ErrorKind::NotFound
            ) =>
        {
            decode(&std::fs::read(path.with_extension("json.bak")).ok()?).ok()
        }
        Err(_) => None,
    }
}

// One writer per main window. An older asynchronous save must never undo
// the final, synchronous snapshot taken by the close handler.
#[derive(Clone, Default)]
pub(crate) struct LayoutWriter {
    revision: u64,
    completed: Arc<std::sync::Mutex<u64>>,
}

impl LayoutWriter {
    pub(super) fn advance(&mut self) -> Self {
        self.revision += 1;
        self.clone()
    }
    pub(super) fn write(self, path: PathBuf, layout: SavedLayout) -> io::Result<()> {
        let mut last = self.completed.lock().unwrap_or_else(|e| e.into_inner());
        if *last >= self.revision {
            return Ok(());
        }
        *last = self.revision;
        let bytes = serde_json::to_vec_pretty(&layout)?;
        match std::fs::read(&path) {
            Ok(previous) if previous == bytes => return Ok(()),
            Ok(previous) => match decode(&previous) {
                Ok(_) => {
                    itinavis_config::write_config(&path.with_extension("json.bak"), &previous)?
                }
                Err(e) if e.kind() == io::ErrorKind::Unsupported => return Err(e),
                Err(_) => {
                    itinavis_config::write_config(&path.with_extension("json.invalid"), &previous)?
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        itinavis_config::write_config(&path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, WindowBounds, WindowPlacement, point, px, size};
    #[test]
    fn disconnected_display_and_new_dpi_keep_the_window_visible() {
        let place = WindowPlacement {
            monitor: None,
            left: 1720.,
            top: -580.,
            width: 1050.,
            height: 4500.,
            maximized: true,
        };
        let screen = Bounds::new(point(px(-1280.), px(30.)), size(px(1280.), px(690.)));
        let window = place.clamp(screen);
        assert!(matches!(window, WindowBounds::Maximized(_)));
        assert_eq!(window.get_bounds().origin, point(px(-1050.), px(30.)));
        assert_eq!(window.get_bounds().size, size(px(1050.), px(690.)));
    }
}
