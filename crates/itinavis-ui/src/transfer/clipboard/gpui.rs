use super::*;

pub(super) struct Clipboard;

impl FileClipboard for Clipboard {
    fn write(paths: &ExternalPaths, cx: &mut App) -> io::Result<()> {
        cx.write_to_clipboard(ClipboardItem::from(ClipboardEntry::ExternalPaths(
            paths.clone(),
        )));
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
impl FileDragPlatform for Workspace {
    type Target = ();
    const DRAG_MODE: FileDragMode = FileDragMode::Gpui;

    #[cfg(target_os = "linux")]
    fn install(win: &Window, cx: &Context<Self>) -> io::Result<Option<Self::Target>> {
        super::linux::install(win, cx)
    }

    fn create_link(source: &Path, destination: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(source, destination)
    }

    fn start_native_drag(
        &mut self,
        _: Option<Self::Target>,
        _: &Rc<DraggedFiles>,
        _: FileDragPaths,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        // GPUI handles both the preview and the handoff on these platforms.
    }
}
