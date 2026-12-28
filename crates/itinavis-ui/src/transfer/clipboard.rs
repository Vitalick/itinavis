//! Both Explorer drops and Paste enter the normal reviewed transfer queue.
use super::*;
use crate::tabs::TabId;
use itinavis_files_ui::{DraggedFiles, FileDragMode, FileDropAction};
use ring::rand::{SecureRandom, SystemRandom};
use std::path::Path;
use std::rc::Rc;
mod links;

#[cfg(any(test, not(any(windows, target_os = "macos"))))]
mod gpui;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(any(test, not(any(windows, target_os = "macos"))))]
use gpui::Clipboard;
#[cfg(all(not(test), target_os = "macos"))]
use macos::Clipboard;
#[cfg(all(not(test), windows))]
use windows::Clipboard;

trait FileClipboard {
    fn write(paths: &ExternalPaths, cx: &mut App) -> io::Result<()>;

    /// Return native file paths if GPUI cannot read this format.
    fn read_native() -> Option<ExternalPaths> {
        None
    }
}

pub(crate) struct FileDropTarget(<Workspace as FileDragPlatform>::Target);

/// Backends that take over the gesture at the drag threshold. The GPUI
/// backend keeps ownership and exports its payload on window exit.
trait FileDragPlatform: Sized + 'static {
    type Target: Copy;
    const DRAG_MODE: FileDragMode;
    fn create_link(source: &Path, destination: &Path) -> io::Result<()>;

    fn native_action(win: &Window, cx: &App) -> Option<FileDropAction> {
        Some(FileDropAction::from_window(win, cx))
    }

    fn install(_: &Window, _: &Context<Self>) -> io::Result<Option<Self::Target>> {
        Ok(None)
    }

    fn start_native_drag(
        &mut self,
        target: Option<Self::Target>,
        files: &Rc<DraggedFiles>,
        paths: FileDragPaths,
        win: &mut Window,
        cx: &mut Context<Self>,
    );
}

struct RemoteSelection {
    token: String,
    pane: WeakEntity<FilePane>,
    session: Option<Weak<crate::remote::Live>>,
    source: Weak<dyn FileSource>,
    path: PathBuf,
    name: String,
    items: Vec<Entry>,
}

impl Global for RemoteSelection {}

fn local_entries(paths: &[PathBuf]) -> io::Result<BTreeMap<PathBuf, Vec<Entry>>> {
    let mut groups = BTreeMap::<PathBuf, Vec<Entry>>::new();
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        if !seen.insert(path) {
            continue;
        }
        let parent = path
            .parent()
            .filter(|_| path.is_absolute())
            .ok_or(io::ErrorKind::InvalidInput)?;
        let item = LocalFiles
            .transfer_info(path)?
            .ok_or(io::ErrorKind::NotFound)?;
        groups.entry(parent.to_owned()).or_default().push(item);
    }
    Ok(groups)
}

impl Workspace {
    pub(crate) fn native_file_drop_action(win: &Window, cx: &App) -> Option<FileDropAction> {
        Self::native_action(win, cx)
    }

    pub(crate) fn install_file_target(
        win: &Window,
        cx: &Context<Self>,
    ) -> io::Result<Option<FileDropTarget>> {
        Self::install(win, cx).map(|target| target.map(FileDropTarget))
    }

    pub(crate) fn configure_file_drag(cx: &mut App) {
        cx.set_global(Self::DRAG_MODE);
    }

    pub(crate) fn drag_files_out(
        &mut self,
        files: &Rc<DraggedFiles>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(paths) = files.native_paths(cx) else {
            return;
        };
        #[cfg(test)]
        if cx.has_global::<crate::transfer::notifications::OutgoingFiles>() {
            if !cx.stop_active_drag(win) {
                return;
            }
            self.drag_origin = Some(files.clone());
            cx.global_mut::<crate::transfer::notifications::OutgoingFiles>()
                .0
                .push(paths);
            return;
        }
        let target = self.file_drop_target.as_ref().map(|target| target.0);
        self.start_native_drag(target, files, paths, win, cx);
    }

    pub(crate) fn file_target(&self, id: TabId, cx: &App) -> Option<Location> {
        if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Transfers) {
            return None;
        }
        let slot = self.files.get(&id)?;
        let pane = slot.pane.read(cx);
        if slot.terminal_tab
            || slot.attempt.is_some()
            || slot.resume.is_some()
            || slot.session.as_ref().is_some_and(|s| s.disconnected())
            || !pane.ready()
            || !pane.writable()
            || self
                .preview
                .as_ref()
                .is_some_and(|p| p.covers(self.group(id)))
        {
            return None;
        }
        Some(pane.folder().clone())
    }

    pub(crate) fn transfer_external(
        &self,
        action: FileDropAction,
        id: TabId,
        directory: Option<PathBuf>,
        paths: &ExternalPaths,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.paths().is_empty() || win.has_active_dialog(cx) {
            return;
        }
        let Some(target) = self.file_target(id, cx) else {
            return;
        };
        if action == FileDropAction::Link
            && !(target.source.as_ref() as &dyn std::any::Any).is::<LocalFiles>()
        {
            return;
        }
        let pane = self.files[&id].pane.entity_id();
        let paths = paths.clone();
        let task = cx.background_spawn(async move { local_entries(paths.paths()) });
        cx.spawn_in(win, async move |w, cx| {
            let result = task.await;
            let _ = w.update_in(cx, |w, win, cx| {
                if win.has_active_dialog(cx)
                    || w.file_target(id, cx).is_none_or(|now| {
                        w.files[&id].pane.entity_id() != pane
                            || !Arc::ptr_eq(&target.source, &now.source)
                            || target.path != now.path
                    })
                {
                    return;
                }
                let mut groups = match result {
                    Ok(groups) => groups,
                    Err(error) => {
                        let key = match action {
                            FileDropAction::Copy => "transfer.actions.copy_error",
                            FileDropAction::Move => "transfer.actions.move_error",
                            FileDropAction::Link => "transfer.link_error",
                        };
                        w.notice = Some(format!("{} · {error}", label(key)));
                        cx.notify();
                        return;
                    }
                };
                let action = match action {
                    FileDropAction::Copy => TaskAction::Copy,
                    FileDropAction::Move => TaskAction::Move,
                    FileDropAction::Link => {
                        let paths = groups.into_values().flatten().map(|e| e.path).collect();
                        let folder =
                            directory.map_or_else(|| target.clone(), |path| target.at(path));
                        w.confirm_file_links(paths, folder, win, cx);
                        return;
                    }
                };
                // A manifest has exactly one source root. Give each source
                // folder its own review, even for Explorer search results.
                if let Some((path, items)) = groups.pop_first() {
                    let name = path.display().to_string();
                    let source = Location {
                        source: Arc::new(LocalFiles),
                        path,
                    };
                    w.transfer_entries_to(
                        action,
                        source,
                        name,
                        items,
                        Some(TransferTarget {
                            tab: id,
                            directory,
                            more: groups,
                        }),
                        win,
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub(crate) fn copy_local_paths(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        if let Err(error) = Clipboard::write(paths, cx) {
            self.notice = Some(format!(
                "{} · {error}",
                label("transfer.actions.copy_error")
            ));
            cx.notify();
        }
    }

    pub(crate) fn copy_files_to_clipboard(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !itinavis_plugins::enabled(itinavis_plugins::Plugin::Transfers)
            || !self.files.contains_key(&self.active)
        {
            cx.propagate();
            return;
        }
        let slot = &self.files[&self.active];
        if !self.focus.is_focused(win)
            || slot.terminal_tab
            || slot.resume.is_some()
            || slot.attempt.is_some()
            || slot.session.as_ref().is_some_and(|s| s.disconnected())
            || win.has_active_dialog(cx)
        {
            cx.propagate();
            return;
        }
        if self.interrupt_listing(cx) {
            return;
        }
        let pane = slot.pane.read(cx);
        let items = pane.selected_items();
        if items.is_empty() || !pane.ready() || pane.is_computer() {
            return;
        }
        let folder = pane.folder().clone();
        if folder.source.local_staging() {
            let paths = ExternalPaths(items.into_iter().map(|item| item.path).collect());
            self.copy_local_paths(&paths, cx);
            return;
        }

        // A virtual path must never be treated as a native path. Only this
        // process can resolve the marker, and it keeps no session alive.
        let mut nonce = [0; 16];
        if SystemRandom::new().fill(&mut nonce).is_err() {
            return;
        }
        let token = format!("itinavis-files-{}", uuid::Uuid::from_bytes(nonce));
        let names = items
            .iter()
            .map(|e| folder.source.display_path(&e.path))
            .collect::<Vec<_>>()
            .join("\n");
        let name = self.transfer_source_name(self.active, &folder, cx);
        cx.set_global(RemoteSelection {
            token: token.clone(),
            pane: slot.pane.downgrade(),
            session: slot.session.as_ref().map(Arc::downgrade),
            source: Arc::downgrade(&folder.source),
            path: folder.path,
            name,
            items,
        });
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(names, token));
    }

    pub(crate) fn paste_files(&self, win: &mut Window, cx: &mut Context<Self>) {
        let id = self.active;
        if !self.focus.is_focused(win) || win.has_active_dialog(cx) {
            cx.propagate();
            return;
        }
        if self.interrupt_listing(cx) {
            return;
        }
        if self.file_target(id, cx).is_none() {
            cx.propagate();
            return;
        }
        if let Some(paths) = Clipboard::read_native() {
            self.transfer_external(FileDropAction::Copy, id, None, &paths, win, cx);
            return;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        for entry in item.entries() {
            if let ClipboardEntry::ExternalPaths(paths) = entry {
                self.transfer_external(FileDropAction::Copy, id, None, paths, win, cx);
                return;
            }
        }
        let Some(clip) = cx.try_global::<RemoteSelection>() else {
            return;
        };
        if item.metadata() != Some(&clip.token)
            || clip
                .session
                .as_ref()
                .is_some_and(|session| session.upgrade().is_none_or(|live| live.disconnected()))
        {
            return;
        }
        let Some(source) = clip.source.upgrade() else {
            return;
        };
        let Some(pane) = clip.pane.upgrade() else {
            return;
        };
        if !Arc::ptr_eq(&pane.read(cx).folder().source, &source) {
            return;
        }
        self.transfer_entries_to(
            TaskAction::Copy,
            Location {
                source,
                path: clip.path.clone(),
            },
            clip.name.clone(),
            clip.items.clone(),
            Some(TransferTarget::new(id, None)),
            win,
            cx,
        );
    }
}
