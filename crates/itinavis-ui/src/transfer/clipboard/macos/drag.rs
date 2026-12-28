//! Hand real local files to AppKit as soon as the left drag crosses the
//! threshold. The drag pasteboard and its icon stack belong to one session.
use crate::Workspace;
use block2::RcBlock;
use gpui_kit::{Context, FileDragPaths, Window};
use itinavis_files_ui::{DraggedFiles, FileDragMode};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingContext, NSDraggingFormation,
    NSDraggingImageComponent, NSDraggingImageComponentIconKey, NSDraggingItem, NSDraggingSession,
    NSDraggingSource, NSEventType, NSPasteboardWriting, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
};
use std::{cell::Cell, ptr::NonNull, rc::Rc};

fn operations(_: NSDraggingContext) -> NSDragOperation {
    NSDragOperation::Copy | NSDragOperation::Move | NSDragOperation::Generic | NSDragOperation::Link
}

struct Session {
    finished: async_channel::Sender<NSDragOperation>,
    internal_move: Cell<bool>,
}

pub(super) fn accept_internal_move(source: &objc2::runtime::AnyObject) -> bool {
    let Some(source) = source.downcast_ref::<ItinavisDragSource>() else {
        return false;
    };
    // The transfer queue refreshes both panes after the user confirms.
    source.ivars().internal_move.set(true);
    true
}

define_class!(
    // SAFETY: AppKit accesses this NSObject and its sender on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Session]
    struct ItinavisDragSource;

    unsafe impl NSObjectProtocol for ItinavisDragSource {}
    unsafe impl NSDraggingSource for ItinavisDragSource {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn mask(&self, _: &NSDraggingSession, context: NSDraggingContext) -> NSDragOperation {
            operations(context)
        }

        #[unsafe(method(ignoreModifierKeysForDraggingSession:))]
        fn ignore_modifiers(&self, _: &NSDraggingSession) -> bool {
            false
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn finished(&self, _: &NSDraggingSession, _: NSPoint, operation: NSDragOperation) {
            let _ = self.ivars().finished.try_send(operation);
        }
    }
);

fn items(paths: &FileDragPaths, at: NSPoint) -> Option<Retained<NSArray<NSDraggingItem>>> {
    let edge = NSSize::new(32., 32.);
    let frame = NSRect::new(NSPoint::new(at.x - 16., at.y - 16.), edge);
    let mut items = Vec::with_capacity(paths.entries().len());
    for (path, directory) in paths.entries() {
        let url = if *directory {
            NSURL::from_directory_path(path)
        } else {
            NSURL::from_file_path(path)
        }?;
        let item = NSDraggingItem::initWithPasteboardWriter(
            NSDraggingItem::alloc(),
            ProtocolObject::<dyn NSPasteboardWriting>::from_ref(&*url),
        );
        item.setDraggingFrame(frame);
        // Request icons only for the items AppKit actually displays. Never
        // put the filename caption or a custom count on top of its badge.
        let name = NSString::from_str(&path.to_string_lossy());
        let provider = RcBlock::new(move || {
            let icon = NSWorkspace::sharedWorkspace().iconForFile(&name);
            // SAFETY: AppKit's icon key and NSImage are valid component inputs.
            unsafe {
                let component = NSDraggingImageComponent::draggingImageComponentWithKey(
                    NSDraggingImageComponentIconKey,
                );
                component.setContents(Some(&icon));
                component.setFrame(NSRect::new(NSPoint::new(0., 0.), edge));
                let parts = NSArray::from_slice(&[&*component]);
                NonNull::new_unchecked(Retained::autorelease_return(parts))
            }
        });
        // SAFETY: AppKit copies the provider and receives an autoreleased,
        // non-null NSArray of NSDraggingImageComponent on every invocation.
        unsafe { item.setImageComponentsProvider(Some(&provider)) };
        items.push(item);
    }
    (!items.is_empty()).then(|| NSArray::from_retained_slice(&items))
}

impl super::super::FileDragPlatform for Workspace {
    type Target = ();
    const DRAG_MODE: FileDragMode = FileDragMode::Native;

    fn create_link(source: &std::path::Path, destination: &std::path::Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink(source, destination)
    }

    fn install(win: &Window, cx: &Context<Self>) -> std::io::Result<Option<Self::Target>> {
        Ok(super::target::install(win, cx))
    }

    fn start_native_drag(
        &mut self,
        _: Option<Self::Target>,
        files: &Rc<DraggedFiles>,
        paths: FileDragPaths,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(event) = NSApplication::sharedApplication(mtm).currentEvent() else {
            return;
        };
        // Use the event delivered to this window. The global button state can
        // already differ by the time AppKit schedules the session.
        if !matches!(
            event.r#type(),
            NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged
        ) {
            return;
        }
        let Some(view) = event.window(mtm).and_then(|w| w.contentView()) else {
            return;
        };
        let at = view.convertPoint_fromView(event.locationInWindow(), None);
        let Some(items) = items(&paths, at) else {
            return;
        };
        if !cx.stop_active_drag(win) {
            return;
        }
        let origin = files.clone();
        // Start outside GPUI's input callback. AppKit can immediately send file
        // events back to the same window and open the copy review.
        cx.spawn_in(win, async move |owner, cx| {
            if view.window().is_none() {
                return;
            }
            if owner
                .update(cx, |w, _| w.drag_origin = Some(origin.clone()))
                .is_err()
            {
                return;
            }
            let (send, receive) = async_channel::bounded(1);
            let source = ItinavisDragSource::alloc(mtm).set_ivars(Session {
                finished: send,
                internal_move: Cell::new(false),
            });
            // SAFETY: all ivars are initialized before NSObject's designated initializer.
            let source: Retained<ItinavisDragSource> = unsafe { msg_send![super(source), init] };
            let session = view.beginDraggingSessionWithItems_event_source(
                &items,
                &event,
                ProtocolObject::from_ref(&*source),
            );
            if items.count() > 1 {
                session.setDraggingFormation(NSDraggingFormation::Pile);
            }

            let result = receive.recv().await;
            let _ = owner.update_in(cx, |w, win, cx| {
                if !w
                    .drag_origin
                    .as_ref()
                    .is_some_and(|active| Rc::ptr_eq(active, &origin))
                {
                    return;
                }
                w.drag_origin = None;
                cx.stop_active_drag(win);
                // Finder performs a move itself. No returned operation is an
                // instruction to delete originals.
                if !source.ivars().internal_move.get()
                    && result.is_ok_and(|op| op.contains(NSDragOperation::Move))
                {
                    w.refresh_location(&origin.folder, cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_drag_leaves_modifiers_to_the_destination() {
        let external = operations(NSDraggingContext::OutsideApplication);
        assert!(
            external
                .contains(NSDragOperation::Copy | NSDragOperation::Move | NSDragOperation::Link)
        );
        assert_eq!(operations(NSDraggingContext::WithinApplication), external);
    }

    #[test]
    fn mac_drag_provides_one_native_item_per_path_at_the_pointer() {
        let paths = FileDragPaths::new([
            ("/tmp/Test #50%.txt".into(), false),
            ("/tmp/Папка".into(), true),
        ]);
        let at = NSPoint::new(50., 85.);
        let files = items(&paths, at).unwrap();
        assert_eq!(files.count(), 2);
        for (i, (path, _)) in paths.entries().iter().enumerate() {
            let item = files.objectAtIndex(i);
            assert_eq!(item.draggingFrame().origin, NSPoint::new(34., 69.));
            let url = item.item().downcast::<NSURL>().unwrap();
            assert_eq!(url.to_file_path().as_ref(), Some(path));
        }
        assert!(items(&FileDragPaths::default(), at).is_none());
    }
}
