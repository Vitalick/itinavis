//! One system gesture, one GPUI file drag. Keep the final operation until
//! the pane (possibly in another window) consumes the submit event.
use super::*;
use itinavis_files_ui::ExternalHover;
use std::cell::Cell;

pub(super) struct FileTarget {
    window: AsyncWindowContext,
    owner: WeakEntity<Workspace>,
}

pub(super) struct Selection {
    paths: ExternalPaths,
    last_position: Cell<Option<Point<Pixels>>>,
}

// GPUI can keep replaying the source window's last mouse move for
// autoscroll after a native drag takes over. Between native callbacks
// only the last position reported by the destination is authoritative.
struct NativeDropPosition {
    window: AnyWindowHandle,
    position: Point<Pixels>,
}

impl Global for NativeDropPosition {}

impl NativeDropPosition {
    fn clear(cx: &mut App) {
        if cx.has_global::<Self>() {
            cx.remove_global::<Self>();
        }
    }
}

impl Workspace {
    pub(crate) fn file_drag_events(root: Div) -> Div {
        if Self::DRAG_MODE != FileDragMode::Native {
            return root;
        }
        root.on_drag_move(|_: &DragMoveEvent<ExternalPaths>, win, cx| {
            let Some(pointer) = cx.try_global::<NativeDropPosition>() else {
                return;
            };
            // GPUI has already moved its hit test before capture. Restore
            // it before any pane or folder can replace the drop target.
            if pointer.window != win.window_handle() {
                win.dispatch_event(PlatformInput::MouseExited(MouseExitEvent::default()), cx);
            } else if win.mouse_position() != pointer.position {
                let position = pointer.position;
                win.dispatch_event(
                    PlatformInput::FileDrop(FileDropEvent::Pending { position }),
                    cx,
                );
            }
            cx.stop_propagation();
        })
    }
}

impl Selection {
    pub(super) fn new(paths: ExternalPaths) -> Self {
        Self {
            paths,
            last_position: Cell::default(),
        }
    }

    fn allows(&self, folder: &Location, action: FileDropAction) -> bool {
        if !(folder.source.as_ref() as &dyn std::any::Any).is::<LocalFiles>() {
            return action != FileDropAction::Link;
        }
        !self.paths.paths().iter().any(|path| {
            folder.path.starts_with(path)
                || (action == FileDropAction::Move
                    && path.parent().is_some_and(|parent| {
                        itinavis_files::same_local_path(parent, &folder.path)
                    }))
        })
    }
}

impl FileTarget {
    pub(super) fn new(window: AsyncWindowContext, owner: WeakEntity<Workspace>) -> Self {
        Self { window, owner }
    }

    pub(super) fn dispatch(
        &self,
        files: &Selection,
        position: impl FnOnce(&Window) -> Point<Pixels>,
        submit: bool,
        request: impl FnOnce(&[PathBuf], &Location) -> Option<FileDropAction>,
    ) -> Option<FileDropAction> {
        self.window
            .clone()
            .update(|win, cx| {
                let position = position(win);
                // A modifier change must update the action without redirecting
                // the drag to a different tab under a stationary pointer.
                let previous = files.last_position.replace(Some(position));
                if previous != Some(position) {
                    NativeDropPosition::clear(cx);
                    if cx.has_global::<ExternalHover>() {
                        cx.remove_global::<ExternalHover>();
                    }
                    let event = if previous.is_none() {
                        FileDropEvent::Entered {
                            position,
                            paths: files.paths.clone(),
                        }
                    } else {
                        FileDropEvent::Pending { position }
                    };
                    win.dispatch_event(PlatformInput::FileDrop(event), cx);
                    if Workspace::DRAG_MODE == FileDragMode::Native && !submit {
                        cx.set_global(NativeDropPosition {
                            window: win.window_handle(),
                            position,
                        });
                    }
                }
                let action = self.owner.upgrade().and_then(|owner| {
                    if win.has_active_dialog(cx) {
                        return None;
                    }
                    let (_, folder) = ExternalHover::destination(cx)?;
                    let action = request(files.paths.paths(), &folder)?;
                    (files.allows(&folder, action)
                        && owner
                            .read(cx)
                            .accepts_native_hover(owner.entity_id(), action, cx))
                    .then_some(action)
                });
                if ExternalHover::action(cx) != action {
                    ExternalHover::set_action(action, cx);
                    win.refresh();
                }
                if submit {
                    NativeDropPosition::clear(cx);
                    let event = if action.is_some() {
                        FileDropEvent::Submit { position }
                    } else {
                        FileDropEvent::Exited
                    };
                    win.dispatch_event(PlatformInput::FileDrop(event), cx);
                }
                action
            })
            .ok()
            .flatten()
    }

    pub(super) fn leave(&self) -> bool {
        self.window
            .clone()
            .update(|win, cx| {
                NativeDropPosition::clear(cx);
                win.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Exited), cx);
                Workspace::workspaces(cx).any(|w| w.read(cx).drag_origin.is_some())
            })
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::{FileTarget, Selection};
    use crate::transfer::notifications::{wait_for, workspace};
    use gpui_kit::{
        AppContext, ExternalPaths, TestAppContext, component::WindowExt, test::TestWindowExt,
    };
    use itinavis_files::{LocalFiles, Location};
    use itinavis_files_ui::FileDropAction::{Copy, Link, Move};
    use std::{fs, path::Path, sync::Arc};

    #[gpui_kit::test]
    async fn file_drag_native_action_changes_without_motion_and_waits_for_review(
        cx: &mut TestAppContext,
    ) {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("item");
        let folder = temp.path().join("folder");
        let output = folder.join("item");
        fs::write(&source, b"source").unwrap();
        fs::create_dir(&folder).unwrap();
        let root = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        let (window, workspace) = workspace(cx, &root).await;
        for (requested, confirm) in [(None, false), (Some(Move), false), (Some(Move), true)] {
            let (receiver, position) = cx
                .update_window(window, |_, win, cx| {
                    win.render_frame(cx);
                    let position = win
                        .find(Arc::<Path>::from(folder.as_path()))
                        .bounds()
                        .center();
                    (
                        FileTarget::new(win.to_async(cx), workspace.downgrade()),
                        position,
                    )
                })
                .unwrap();
            let selection = Selection::new(ExternalPaths([source.clone()].into_iter().collect()));
            for hover in [Some(Copy), Some(Move), None, Some(Link), Some(Copy)] {
                assert_eq!(
                    receiver.dispatch(&selection, |_| position, false, |_, _| hover),
                    hover
                );
            }
            assert_eq!(
                receiver.dispatch(&selection, |_| position, true, |_, _| requested),
                requested
            );
            cx.run_until_parked();
            assert_eq!(fs::read(&source).unwrap(), b"source");
            assert!(!output.exists());
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(win.has_active_dialog(cx), requested.is_some());
                if requested.is_some() {
                    assert_eq!(win.find("tx-path").value(), folder.to_str());
                    if confirm {
                        win.click("ok", cx);
                    } else {
                        win.press("escape", cx);
                    }
                }
            })
            .unwrap();
            cx.run_until_parked();
        }
        wait_for(cx, &workspace, |w| !w.transfers.busy());
        assert_eq!(fs::read(output).unwrap(), b"source");
        assert!(!source.exists());
    }
}
