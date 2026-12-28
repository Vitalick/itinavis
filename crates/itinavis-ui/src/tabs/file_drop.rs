use super::*;
use itinavis_files::{Kind, transfer::Action};
use itinavis_files_ui::{
    DraggedFiles, DropSource, ExternalHover, FileDrag, FileDropAction, FolderDrop,
};
use std::path::Path;

impl Workspace {
    // OLE and AppKit report our own returning drag as ExternalPaths. Route it back
    // through the original tab/selection checks while the native loop is live.
    fn drop_native(
        &self,
        id: TabId,
        directory: Option<PathBuf>,
        paths: &ExternalPaths,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(files) = &self.drag_origin {
            if let Some((pane, folder)) = ExternalHover::destination(cx) {
                files.hover(pane, &folder);
                self.drop_internal(id, directory, files, win, cx);
            }
            return;
        }
        self.copy_external(id, directory, paths, win, cx);
    }

    #[cfg(windows)]
    pub(crate) fn accepts_native_hover(&self, cx: &App) -> bool {
        let Some((pane, folder)) = ExternalHover::destination(cx) else {
            return false;
        };
        let Some((&id, _)) = self
            .files
            .iter()
            .find(|(_, slot)| slot.pane.entity_id() == pane)
        else {
            return false;
        };
        let Some(base) = self.file_target(id, cx) else {
            return false;
        };
        if !Arc::ptr_eq(&base.source, &folder.source)
            || (base.path != folder.path && folder.path.parent() != Some(&base.path))
        {
            return false;
        }
        self.drag_origin.as_ref().is_none_or(|files| {
            files.hover(pane, &folder);
            self.accepts_file_drop(id, files, Some(&folder.path), cx)
        })
    }

    fn accepts_file_drop(
        &self,
        id: TabId,
        files: &DraggedFiles,
        child: Option<&Path>,
        cx: &App,
    ) -> bool {
        let Some(folder) = self.file_target(id, cx) else {
            return false;
        };
        let target = child.map_or_else(|| folder.clone(), |p| folder.at(p.to_owned()));
        if !files.matches_target(self.files[&id].pane.entity_id(), &target) {
            return false;
        }
        if files.folder.same_storage(&target) {
            let path = target.storage_path();
            if files.folder.storage_path() == path
                || files.entries.iter().any(|e| {
                    e.kind == Kind::Folder
                        && path.starts_with(files.folder.source.storage_path(&e.path))
                })
            {
                return false;
            }
        }
        // Never reinterpret a stale drag as the new active tab or selection.
        self.files.values().any(|source| {
            if source.pane.entity_id() != files.pane.entity_id()
                || source.terminal_tab
                || source.attempt.is_some()
                || source.resume.is_some()
                || source.session.as_ref().is_some_and(|s| s.disconnected())
            {
                return false;
            }
            let pane = source.pane.read(cx);
            let folder = pane.folder();
            pane.ready()
                && !pane.is_computer()
                && Arc::ptr_eq(&files.folder.source, &folder.source)
                && files.folder.path == folder.path
        })
    }

    fn drop_internal(
        &self,
        id: TabId,
        directory: Option<PathBuf>,
        files: &DraggedFiles,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if win.has_active_dialog(cx) || !self.accepts_file_drop(id, files, directory.as_deref(), cx)
        {
            return;
        }
        let Some((&origin, _)) = self
            .files
            .iter()
            .find(|(_, s)| s.pane.entity_id() == files.pane.entity_id())
        else {
            return;
        };
        let operation = files.submitted.take().unwrap_or_else(|| {
            FileDropAction::requested(
                Self::drop_modifiers(self.drag_origin.is_some(), win),
                cx.platform_info().is_mac(),
                FileDropAction::Copy,
            )
        });
        if !files.can_drop(operation, cx) {
            return;
        }
        let action = match operation {
            FileDropAction::Copy => Action::Copy,
            FileDropAction::Move => Action::Move,
            FileDropAction::Link => {
                if let Some(mut target) = self.file_target(id, cx) {
                    if let Some(path) = directory {
                        target.path = path;
                    }
                    self.confirm_file_links(files, target, win, cx);
                }
                return;
            }
        };
        let source_name = self.transfer_source_name(origin, &files.folder, cx);
        self.transfer_entries_to(
            action,
            files.folder.clone(),
            source_name,
            files.entries.clone(),
            Some(crate::transfer::TransferTarget::new(id, directory)),
            win,
            cx,
        );
    }

    pub(crate) fn drop_on_folder(
        &self,
        id: TabId,
        drop: &FolderDrop,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(base) = self.file_target(id, cx) else {
            return;
        };
        if !Arc::ptr_eq(&base.source, &drop.folder.source)
            || drop.folder.path.parent() != Some(base.path.as_path())
        {
            return;
        }
        let target = Some(drop.folder.path.clone());
        match &drop.source {
            DropSource::Pane(files) => self.drop_internal(id, target, files, win, cx),
            DropSource::External(paths) => {
                if ExternalHover::matches(self.files[&id].pane.entity_id(), &drop.folder, cx) {
                    self.drop_native(id, target, paths, win, cx);
                }
            }
        }
    }

    pub(super) fn file_drop_target<E: InteractiveElement>(
        &self,
        element: E,
        id: TabId,
        header: bool,
        cx: &Context<Self>,
    ) -> E {
        let owner = cx.weak_entity();
        let external = owner.clone();
        element
            .on_drag_move(
                cx.listener(move |w, event: &DragMoveEvent<ExternalPaths>, win, cx| {
                    if event.bounds.contains(&event.event.position)
                        && let Some(slot) = w.files.get(&id)
                    {
                        // GPUI translates native drag events *after* deciding
                        // input modality. After a key (e.g. Esc) it suppresses
                        // all drop hit tests until a real pointer move.
                        if win.last_input_was_keyboard() {
                            win.dispatch_event(PlatformInput::MouseMove(event.event.clone()), cx);
                        }
                        let folder = slot.pane.read(cx).folder().clone();
                        ExternalHover::record(slot.pane.entity_id(), &folder, cx);
                    }
                }),
            )
            .on_drag_move(
                cx.listener(move |w, event: &DragMoveEvent<FileDrag>, _, cx| {
                    if event.bounds.contains(&event.event.position)
                        && let Some(slot) = w.files.get(&id)
                        && let Some(files) = event.drag(cx).files()
                    {
                        files.hover(slot.pane.entity_id(), slot.pane.read(cx).folder());
                    }
                }),
            )
            .drag_over::<FileDrag>(move |style, drag, _, cx| {
                if !owner.upgrade().is_some_and(|w| {
                    drag.files()
                        .is_some_and(|files| w.read(cx).accepts_file_drop(id, files, None, cx))
                }) {
                    return style;
                }
                if header {
                    style
                        .bg(cx.theme().list_active)
                        .border_b_2()
                        .border_color(cx.theme().primary)
                } else {
                    style.border_2().border_color(cx.theme().primary)
                }
            })
            .drag_over::<ExternalPaths>(move |style, _, _, cx| {
                if !cx.has_global::<ExternalHover>()
                    || external
                        .upgrade()
                        .is_none_or(|w| w.read(cx).file_target(id, cx).is_none())
                {
                    return style;
                }
                if header {
                    style
                        .bg(cx.theme().list_active)
                        .border_b_2()
                        .border_color(cx.theme().primary)
                } else {
                    style.border_2().border_color(cx.theme().primary)
                }
            })
            .on_drop(cx.listener(move |w, drag: &FileDrag, win, cx| {
                cx.stop_propagation();
                if let Some(files) = drag.files() {
                    w.drop_internal(id, None, files, win, cx);
                }
            }))
            .on_drop(cx.listener(move |w, paths: &ExternalPaths, win, cx| {
                cx.stop_propagation();
                if let Some(slot) = w.files.get(&id)
                    && ExternalHover::matches(
                        slot.pane.entity_id(),
                        slot.pane.read(cx).folder(),
                        cx,
                    )
                {
                    w.drop_native(id, None, paths, win, cx);
                }
            }))
    }
}
