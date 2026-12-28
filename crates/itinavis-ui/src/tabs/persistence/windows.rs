use super::*;
use std::io;

#[cfg(not(windows))]
mod gpui;
#[cfg(windows)]
mod win32;

trait WindowMode {
    fn minimized(&self) -> bool;
    fn launcher_forces_normal_window() -> bool;
}

pub(crate) struct StartupWindow {
    pub(crate) bounds: WindowBounds,
    maximize_after_show: bool,
}

impl StartupWindow {
    pub(crate) fn new(requested: WindowBounds) -> Self {
        Self::for_launch(requested, Window::launcher_forces_normal_window())
    }

    fn for_launch(requested: WindowBounds, forces_normal_window: bool) -> Self {
        if let WindowBounds::Maximized(rect) = requested
            && forces_normal_window
        {
            return Self {
                bounds: WindowBounds::Windowed(rect),
                maximize_after_show: true,
            };
        }
        Self {
            bounds: requested,
            maximize_after_show: false,
        }
    }

    pub(crate) fn restore_after_first_frame(self, win: &Window, cx: &App) {
        if !self.maximize_after_show {
            return;
        }
        // GPUI presents the first frame inside the native show task. Queue
        // the maximize on the UI thread after that task has returned.
        win.spawn(cx, async |cx| {
            let _ = cx.update(|win, _| {
                if !win.minimized() && !win.is_fullscreen() && !win.is_maximized() {
                    win.zoom_window();
                }
            });
        })
        .detach();
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct WindowPlacement {
    monitor: Option<String>,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    maximized: bool,
    #[serde(default)]
    fullscreen: bool,
}

impl WindowPlacement {
    pub(crate) fn capture(win: &Window, cx: &App) -> Option<Self> {
        // A minimized Windows window can still report a valid restore
        // rectangle, but no longer reports that it was maximized.
        if win.minimized() {
            return None;
        }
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
            maximized: matches!(state, WindowBounds::Maximized(_)) || win.is_maximized(),
            fullscreen: matches!(state, WindowBounds::Fullscreen(_)),
        })
    }

    fn clamp(&self, screen: Bounds<Pixels>) -> WindowBounds {
        let width = px(self.width).max(px(760.)).min(screen.size.width);
        let height = px(self.height).max(px(480.)).min(screen.size.height);
        let x = screen.origin.x + px(self.left).max(px(0.)).min(screen.size.width - width);
        let y = screen.origin.y + px(self.top).max(px(0.)).min(screen.size.height - height);
        let rect = Bounds::new(point(x, y), size(width, height));
        if self.fullscreen {
            WindowBounds::Fullscreen(rect)
        } else if self.maximized {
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
            .or_else(|| cx.primary_display())
            .or_else(|| cx.displays().into_iter().next())?;
        Some((self.clamp(monitor.visible_bounds()), monitor.id()))
    }

    #[cfg(test)]
    fn save(&self) -> io::Result<()> {
        settings::write_json(&settings::config_file("window.json")?, self)
    }

    fn read() -> Option<Self> {
        let path = settings::config_file("window.json").ok()?;
        settings::read_json::<Option<Self>>(&path).ok().flatten()
    }
}

pub(crate) fn initial_bounds(cx: &App) -> (WindowBounds, Option<DisplayId>) {
    // The window can have moved since the last tab snapshot. A separate
    // file also works with session restore disabled and on the start page.
    let saved = WindowPlacement::read().or_else(|| read_layout().and_then(|s| s.placement));
    if let Some((bounds, display)) = saved.and_then(|place| place.bounds(cx)) {
        // The Windows backend validates the supplied bounds against this
        // specific display and otherwise silently recenters on the primary.
        return (bounds, Some(display));
    }
    (
        WindowBounds::Windowed(Bounds::centered(None, size(px(1060.), px(700.)), cx)),
        None,
    )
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
    match itinavis_config::read_config(&path).and_then(|b| decode(&b)) {
        Ok(saved) => Some(saved),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof | io::ErrorKind::NotFound
            ) =>
        {
            decode(&itinavis_config::read_config(path.with_extension("json.bak")).ok()?).ok()
        }
        Err(_) => None,
    }
}

// One writer per main window. An older asynchronous save must never undo
// the final, synchronous snapshot taken by the close handler.
#[derive(Clone, Default)]
pub(crate) struct LayoutWriter {
    revision: u64,
    placed: Arc<std::sync::Mutex<u64>>,
    completed: Arc<std::sync::Mutex<u64>>,
}

impl LayoutWriter {
    pub(super) fn advance(&mut self) -> Self {
        self.revision += 1;
        self.clone()
    }
    pub(super) fn write_placement(
        self,
        path: PathBuf,
        placement: &WindowPlacement,
    ) -> io::Result<()> {
        let mut last = self.placed.lock().unwrap_or_else(|e| e.into_inner());
        if *last < self.revision {
            *last = self.revision;
            settings::write_json(&path, placement)?;
        }
        Ok(())
    }

    pub(super) fn write(self, path: PathBuf, layout: SavedLayout) -> io::Result<()> {
        let mut last = self.completed.lock().unwrap_or_else(|e| e.into_inner());
        if *last >= self.revision {
            return Ok(());
        }
        *last = self.revision;
        let bytes = serde_json::to_vec_pretty(&layout)?;
        match itinavis_config::read_config(&path) {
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
    use super::{Bounds, StartupWindow, WindowBounds, WindowPlacement, point, px, size};

    #[test]
    fn only_a_forced_normal_launch_defers_maximizing_the_window() {
        let rect = Bounds::new(point(px(-1920.), px(0.)), size(px(1920.), px(1040.)));
        let maximized = WindowBounds::Maximized(rect);
        let windowed = WindowBounds::Windowed(rect);
        let deferred = StartupWindow::for_launch(maximized, true);
        assert_eq!(deferred.bounds, windowed);
        assert!(deferred.maximize_after_show);
        for (requested, forced) in [
            (maximized, false),
            (windowed, true),
            (WindowBounds::Fullscreen(rect), true),
        ] {
            let startup = StartupWindow::for_launch(requested, forced);
            assert_eq!(startup.bounds, requested);
            assert!(!startup.maximize_after_show);
        }
    }

    #[test]
    fn disconnected_display_and_new_dpi_keep_the_window_visible() {
        let place = WindowPlacement {
            monitor: None,
            left: 1720.,
            top: -580.,
            width: 1050.,
            height: 4500.,
            maximized: true,
            fullscreen: false,
        };
        let screen = Bounds::new(point(px(-1280.), px(30.)), size(px(1280.), px(690.)));
        let window = place.clamp(screen);
        assert!(matches!(window, WindowBounds::Maximized(_)));
        assert_eq!(window.get_bounds().origin, point(px(-1050.), px(30.)));
        assert_eq!(window.get_bounds().size, size(px(1050.), px(690.)));
    }

    #[gpui_kit::test]
    fn startup_keeps_the_display_and_window_mode_without_restoring_tabs(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let second = super::DisplayId::new(72);
        cx.simulate_display_added(second, None);
        let mut settings = super::Settings::read();
        settings.restore_layout = false;
        settings.save().unwrap();
        let mut place = WindowPlacement {
            monitor: cx
                .update(|cx| Some(cx.find_display(second).unwrap().uuid().unwrap().to_string())),
            left: 140.,
            top: 50.,
            width: 1100.,
            height: 630.,
            maximized: true,
            fullscreen: false,
        };
        place.save().unwrap();
        cx.update(|cx| {
            let (bounds, display) = super::initial_bounds(cx);
            assert_eq!(display, Some(second));
            assert!(matches!(bounds, WindowBounds::Maximized(_)));
            assert_eq!(bounds.get_bounds().origin, point(px(140.), px(50.)));
            assert_eq!(bounds.get_bounds().size, size(px(1100.), px(630.)));
        });
        cx.simulate_display_removed(second);
        place.fullscreen = true;
        place.save().unwrap();
        cx.update(|cx| {
            let (bounds, display) = super::initial_bounds(cx);
            assert_eq!(display, Some(cx.primary_display().unwrap().id()));
            assert!(matches!(bounds, WindowBounds::Fullscreen(_)));
        });
    }

    #[gpui_kit::test]
    async fn moving_without_session_restore_persists_before_close(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use super::{LocalFiles, Location, Workspace, settings};
        use gpui_kit::AppContext as _;
        let dir = tempfile::tempdir().unwrap();
        let folder = Location {
            source: std::sync::Arc::new(LocalFiles),
            path: dir.path().into(),
        };
        let (_, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::new(folder, win, cx))
                })
            })
            .await
            .unwrap();
        cx.run_until_parked();
        let place = WindowPlacement {
            monitor: None,
            left: 110.,
            top: 35.,
            width: 940.,
            height: 610.,
            maximized: true,
            fullscreen: false,
        };
        let older = cx.update(|cx| {
            workspace.update(cx, |w, cx| {
                w.settings.restore_layout = false;
                w.placement = Some(place.clone());
                w.schedule_placement_save(cx);
                w.layout_writer.advance()
            })
        });
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(350));
        cx.run_until_parked();
        assert_eq!(WindowPlacement::read().as_ref(), Some(&place));
        let path = settings::config_file("window.json").unwrap();
        let stale = WindowPlacement {
            maximized: false,
            ..place.clone()
        };
        older.write_placement(path, &stale).unwrap();
        assert_eq!(WindowPlacement::read(), Some(place));
    }

    #[test]
    fn older_placements_have_a_separate_maximized_state() {
        let saved: WindowPlacement = serde_json::from_str(
            r#"{"monitor":null,"left":40,"top":80,"width":940,"height":620,"maximized":true}"#,
        )
        .unwrap();
        let screen = Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1080.)));
        assert!(matches!(saved.clamp(screen), WindowBounds::Maximized(_)));
    }
}
