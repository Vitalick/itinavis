use super::*;
use itinavis_files::transfer::Action;
use itinavis_files_ui::{
    DraggedFiles, DropSource, ExternalHover, FileDrag, FileDropAction, FolderDrop,
};
use std::path::Path;

impl Workspace {
    // The source window owns the drag until the OS ends the native session.
    // The receiver may be a different workspace, already borrowed for update.
    fn native_drag(&self, receiver: EntityId, cx: &App) -> Option<std::rc::Rc<DraggedFiles>> {
        self.drag_origin.clone().or_else(|| {
            Self::workspaces(cx)
                .filter(|w| w.entity_id() != receiver)
                .find_map(|w| w.read(cx).drag_origin.clone())
        })
    }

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
        // The native target captured the operation at button release. A
        // folder's deferred pane event can arrive after the keys change.
        let Some(action) = ExternalHover::action(cx) else {
            return;
        };
        if let Some(files) = self.native_drag(cx.entity_id(), cx) {
            if self.accepts_native_hover(cx.entity_id(), action, cx) {
                files.submitted.set(Some(action));
                self.drop_internal(id, directory, &files, win, cx);
            }
        } else {
            self.transfer_external(action, id, directory, paths, win, cx);
        }
    }

    pub(crate) fn accepts_native_hover(
        &self,
        receiver: EntityId,
        operation: FileDropAction,
        cx: &App,
    ) -> bool {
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
        self.native_drag(receiver, cx).is_none_or(|files| {
            files.hover(pane, &folder);
            self.file_drop_source(receiver, id, &files, Some(&folder.path), operation, cx)
                .is_some()
        })
    }

    fn file_drop_source<'a>(
        &'a self,
        receiver: EntityId,
        id: TabId,
        files: &DraggedFiles,
        child: Option<&Path>,
        operation: FileDropAction,
        cx: &'a App,
    ) -> Option<(&'a Self, TabId)> {
        let folder = self.file_target(id, cx)?;
        let target = child.map_or_else(|| folder.clone(), |p| folder.at(p.to_owned()));
        if !files.matches_target(self.files[&id].pane.entity_id(), &target)
            || !files.can_drop(operation, cx)
        {
            return None;
        }
        // Never reinterpret a stale drag as the new active tab or selection.
        let others = Self::workspaces(cx)
            .filter(|w| w.entity_id() != receiver)
            .map(|w| w.read(cx));
        std::iter::once(self).chain(others).find_map(|workspace| {
            let (&origin, source) = workspace
                .files
                .iter()
                .find(|(_, s)| s.pane.entity_id() == files.pane.entity_id())?;
            if source.terminal_tab
                || source.attempt.is_some()
                || source.resume.is_some()
                || source.session.as_ref().is_some_and(|s| s.disconnected())
            {
                return None;
            }
            let pane = source.pane.read(cx);
            let folder = pane.folder();
            (pane.ready() && files.folder.same_location(folder)).then_some((workspace, origin))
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
        if win.has_active_dialog(cx) {
            return;
        }
        let operation = files
            .submitted
            .take()
            .unwrap_or_else(|| FileDropAction::from_window(win, cx));
        let Some((source, origin)) = self.file_drop_source(
            cx.entity_id(),
            id,
            files,
            directory.as_deref(),
            operation,
            cx,
        ) else {
            return;
        };
        let action = match operation {
            FileDropAction::Copy => Action::Copy,
            FileDropAction::Move => Action::Move,
            FileDropAction::Link => {
                if let Some(mut target) = self.file_target(id, cx) {
                    if let Some(path) = directory {
                        target.path = path;
                    }
                    let paths = files.entries.iter().map(|e| e.path.clone()).collect();
                    self.confirm_file_links(paths, target, win, cx);
                }
                return;
            }
        };
        let source_name = source.transfer_source_name(origin, &files.folder, cx);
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
            .drag_over::<FileDrag>(move |style, drag, win, cx| {
                if !owner.upgrade().is_some_and(|w| {
                    drag.files().is_some_and(|files| {
                        w.read(cx)
                            .file_drop_source(
                                w.entity_id(),
                                id,
                                files,
                                None,
                                FileDropAction::from_window(win, cx),
                                cx,
                            )
                            .is_some()
                    })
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
                if ExternalHover::action(cx).is_none()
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
