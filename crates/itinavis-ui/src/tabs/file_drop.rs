use super::*;
use itinavis_files::transfer::Action;
use itinavis_files_ui::FileDrag;

impl Workspace {
    fn accepts_file_drop(&self, id: TabId, drag: &FileDrag, cx: &App) -> bool {
        let Some(files) = drag.files() else {
            return false;
        };
        let Some(slot) = self.files.get(&id) else {
            return false;
        };
        let pane = slot.pane.read(cx);
        if slot.terminal_tab
            || slot.resume.is_some()
            || slot.attempt.is_some()
            || slot.session.as_ref().is_some_and(|s| s.disconnected())
            || !pane.ready()
            || !pane.writable()
            || self
                .preview
                .as_ref()
                .is_some_and(|p| p.target == self.group(id))
            || slot.pane.entity_id() == files.pane.entity_id()
        {
            return false;
        }
        let target = pane.folder();
        if !files.matches_target(slot.pane.entity_id(), target) {
            return false;
        }
        if files.folder.same_storage(target) && files.folder.storage_path() == target.storage_path()
        {
            return false;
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

    pub(super) fn file_drop_target<E: InteractiveElement>(
        &self,
        element: E,
        id: TabId,
        header: bool,
        cx: &Context<Self>,
    ) -> E {
        let owner = cx.weak_entity();
        element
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
                if !owner
                    .upgrade()
                    .is_some_and(|w| w.read(cx).accepts_file_drop(id, drag, cx))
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
                if win.has_active_dialog(cx) || !w.accepts_file_drop(id, drag, cx) {
                    return;
                }
                let Some(files) = drag.files() else { return };
                let Some((&origin, _)) = w
                    .files
                    .iter()
                    .find(|(_, s)| s.pane.entity_id() == files.pane.entity_id())
                else {
                    return;
                };
                let source_name = w.transfer_source_name(origin, &files.folder, cx);
                w.transfer_entries_to(
                    Action::Copy,
                    files.folder.clone(),
                    source_name,
                    files.entries.clone(),
                    Some(id),
                    win,
                    cx,
                );
            }))
    }
}
