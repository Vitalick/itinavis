//! AppKit dispatches file URLs to the closest registered ancestor of the
//! hit view. Leave GPUI's view in charge of ordinary input and rendering.
use super::super::target::{FileTarget, Selection};
use crate::Workspace;
use gpui_kit::{Context, ExternalPaths, Modifiers, Pixels, Point, Window, point, px};
use itinavis_files_ui::FileDropAction;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSDragOperation as Operation, NSDraggingDestination, NSDraggingInfo, NSEvent,
    NSEventModifierFlags as Flags, NSPasteboard, NSPasteboardTypeFileURL, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::RefCell, rc::Rc};

#[cfg(test)]
mod tests;

struct Destination {
    target: FileTarget,
    files: RefCell<Option<Rc<Selection>>>,
}

type Info = ProtocolObject<dyn NSDraggingInfo>;

define_class!(
    // SAFETY: AppKit creates and calls this view only on the main thread.
    // The Rust fields live exactly as long as the view below the content view.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Destination]
    struct ItinavisFileDropView;

    unsafe impl NSObjectProtocol for ItinavisFileDropView {}
    unsafe impl NSDraggingDestination for ItinavisFileDropView {
        #[unsafe(method(draggingEntered:))]
        fn enter(&self, sender: &Info) -> Operation {
            self.ivars().enter(&sender.draggingPasteboard());
            self.update_drag(sender, false)
        }

        #[unsafe(method(draggingUpdated:))]
        fn update(&self, sender: &Info) -> Operation {
            self.update_drag(sender, false)
        }

        #[unsafe(method(draggingExited:))]
        fn exit(&self, _: Option<&Info>) {
            self.ivars().cancel_drag();
        }

        #[unsafe(method(draggingEnded:))]
        fn end(&self, _: &Info) {
            self.ivars().cancel_drag();
        }

        #[unsafe(method(wantsPeriodicDraggingUpdates))]
        fn periodic_updates(&self) -> bool {
            true
        }

        #[unsafe(method(performDragOperation:))]
        fn submit(&self, sender: &Info) -> bool {
            // Itinavis still has to ask for confirmation. Never tell a source
            // that a move succeeded and that it can now remove the original.
            matches!(
                self.update_drag(sender, true),
                Operation::Copy | Operation::Link
            )
        }
    }
);

fn requested(flags: Flags, allowed: Operation) -> Option<(FileDropAction, Operation)> {
    let keys = Modifiers {
        alt: flags.contains(Flags::Option),
        platform: flags.contains(Flags::Command),
        shift: flags.contains(Flags::Shift),
        ..Default::default()
    };
    let action = FileDropAction::requested(keys, true, FileDropAction::Copy);
    let operation = match action {
        FileDropAction::Copy => Operation::Copy,
        FileDropAction::Link => Operation::Link,
        FileDropAction::Move if keys.platform && allowed.contains(Operation::Generic) => {
            Operation::Generic
        }
        FileDropAction::Move => Operation::Move,
    };
    allowed.contains(operation).then_some((action, operation))
}

impl ItinavisFileDropView {
    fn update_drag(&self, sender: &Info, submit: bool) -> Operation {
        let at = self.convertPoint_fromView(sender.draggingLocation(), None);
        let position = point(
            px(at.x as f32),
            px((self.bounds().size.height - at.y) as f32),
        );
        self.ivars().update_drag(
            position,
            NSEvent::modifierFlags_class(),
            sender.draggingSourceOperationMask(),
            submit,
        )
    }
}

impl Destination {
    fn enter(&self, board: &NSPasteboard) {
        self.cancel_drag();
        if let Some(paths) = super::read_paths(board) {
            let files = Selection::new(ExternalPaths(paths.into()));
            self.files.replace(Some(Rc::new(files)));
        }
    }

    fn cancel_drag(&self) {
        if self.files.take().is_some() {
            self.target.leave();
        }
    }

    fn update_drag(
        &self,
        position: Point<Pixels>,
        flags: Flags,
        allowed: Operation,
        submit: bool,
    ) -> Operation {
        let Some(files) = (if submit {
            self.files.take()
        } else {
            self.files.borrow().clone()
        }) else {
            return Operation::None;
        };
        let choice = requested(flags, allowed);
        self.target
            .dispatch(
                &files,
                |_| position,
                submit,
                |_, _| choice.map(|(action, _)| action),
            )
            .and(choice)
            .map_or(Operation::None, |(_, effect)| effect)
    }
}

pub(super) fn install(win: &Window, cx: &Context<Workspace>) -> Option<()> {
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(win).ok()?.as_raw() else {
        return None;
    };
    let mtm = MainThreadMarker::new()?;
    // SAFETY: GPUI supplies a live NSView. Retain it while moving it into
    // the file destination so replacing its superview cannot release it.
    let view = unsafe { Retained::retain(handle.ns_view.cast::<NSView>().as_ptr()) }?;
    let window = view.window()?;
    // SAFETY: the retained window owns the live view hierarchy on this thread.
    let parent = unsafe { view.superview() }?;
    let responder = window.firstResponder();
    let target = ItinavisFileDropView::alloc(mtm).set_ivars(Destination {
        target: FileTarget::new(win.to_async(cx), cx.weak_entity()),
        files: RefCell::default(),
    });
    // SAFETY: all ivars are initialized. NSView owns the returned subview
    // after replacement. AppKit's file URL type is an immutable constant.
    let target: Retained<ItinavisFileDropView> =
        unsafe { msg_send![super(target), initWithFrame: view.frame()] };
    target.setAutoresizingMask(view.autoresizingMask());
    // GPUI registers legacy filenames on NSWindow, not on its drawing
    // view. File URLs reach this nearer destination before that fallback.
    target.registerForDraggedTypes(&NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]));
    parent.replaceSubview_with(&view, &target);
    target.addSubview(&view);
    view.setFrame(target.bounds());
    if let Some(responder) = responder {
        window.makeFirstResponder(Some(&responder));
    }
    Some(())
}

#[test]
fn finder_drag_respects_the_filtered_source_mask() {
    use FileDropAction::{Copy, Link, Move};
    assert_eq!(
        requested(Flags::Option, Operation::Copy),
        Some((Copy, Operation::Copy))
    );
    assert_eq!(
        requested(Flags::Command, Operation::Generic),
        Some((Move, Operation::Generic))
    );
    assert_eq!(
        requested(Flags::Command, Operation::Move),
        Some((Move, Operation::Move))
    );
    assert_eq!(
        requested(Flags::Command | Flags::Option, Operation::Link),
        Some((Link, Operation::Link))
    );
    assert_eq!(requested(Flags::Command, Operation::Copy), None);
    assert_eq!(
        requested(Flags::Command | Flags::Option, Operation::Copy),
        None
    );
}
