//! Present the system panels after menu tracking has returned to the main run loop.
use block2::RcBlock;
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSApplication, NSResponder, NSSharingService, NSSharingServicePicker,
    NSSharingServicePickerDelegate, NSView,
};
use objc2_foundation::{
    NSArray, NSObjectProtocol, NSPoint, NSRect, NSRectEdge, NSRunLoop, NSSize, NSURL,
};
use objc2_quick_look_ui::{QLPreviewItem, QLPreviewPanel, QLPreviewPanelDataSource};
use std::cell::{OnceCell, RefCell};

type Files = Retained<NSArray<NSURL>>;

pub(super) struct Host {
    view: Retained<NSView>,
    anchor: NSRect,
}

impl Host {
    pub(super) fn capture(mtm: MainThreadMarker, screen: NSPoint) -> Option<Self> {
        let window = NSApplication::sharedApplication(mtm).keyWindow()?;
        let view = window.contentView()?;
        // AppKit uses points, including on Retina displays. Preserve the click,
        // not the later location over the Share command or the screen origin.
        let local = view.convertPoint_fromView(window.convertPointFromScreen(screen), None);
        Some(Self {
            anchor: anchor(local, view.bounds()),
            view,
        })
    }

    pub(super) fn present(self, files: Files, share: bool) {
        let block = RcBlock::new(move || {
            if !self.view.window().is_some_and(|w| w.isKeyWindow()) {
                return;
            }
            // AppKit keeps non-owning references to both delegates. There is
            // one shared Quick Look panel and at most one active share picker.
            thread_local! {
                static CONTROLLER: OnceCell<Retained<ItinavisPanels>> = const { OnceCell::new() };
            }
            CONTROLLER.with(|controller| {
                let controller = controller.get_or_init(|| ItinavisPanels::new(self.view.mtm()));
                if share {
                    controller.share(&self, &files);
                } else {
                    controller.preview(&self.view, files.clone());
                }
            });
        });
        // SAFETY: scheduled from and executed on the main thread. The loop
        // copies the block, retaining its view and URLs across menu dismissal.
        unsafe { NSRunLoop::mainRunLoop().performBlock(&block) };
    }
}

fn anchor(point: NSPoint, bounds: NSRect) -> NSRect {
    let clamp = |p: f64, start: f64, length: f64| p.clamp(start, start + (length - 1.).max(0.));
    NSRect::new(
        NSPoint::new(
            clamp(point.x, bounds.origin.x, bounds.size.width),
            clamp(point.y, bounds.origin.y, bounds.size.height),
        ),
        NSSize::new(1., 1.),
    )
}

#[derive(Default)]
struct State {
    picker: RefCell<Option<Retained<NSSharingServicePicker>>>,
    host: RefCell<Option<Weak<NSView>>>,
    files: RefCell<Option<Files>>,
}

define_class!(
    // SAFETY: NSResponder state and all panel callbacks are main-thread only.
    #[unsafe(super = NSResponder)]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct ItinavisPanels;

    unsafe impl NSObjectProtocol for ItinavisPanels {}

    unsafe impl NSSharingServicePickerDelegate for ItinavisPanels {
        #[unsafe(method(sharingServicePicker:didChooseSharingService:))]
        fn finished(&self, picker: &NSSharingServicePicker, _: Option<&NSSharingService>) {
            self.ivars().picker.borrow_mut().take_if(|p| std::ptr::eq(&**p, picker));
        }
    }

    impl ItinavisPanels {
        #[unsafe(method(acceptsPreviewPanelControl:))]
        fn accepts(&self, _: &QLPreviewPanel) -> bool {
            self.ivars().files.borrow().is_some()
        }

        #[unsafe(method(beginPreviewPanelControl:))]
        fn begin(&self, panel: &QLPreviewPanel) {
            // SAFETY: AppKit granted us control and the delegate outlives the panel.
            unsafe { panel.setDataSource(Some(ProtocolObject::from_ref(self))) };
        }

        #[unsafe(method(endPreviewPanelControl:))]
        fn end(&self, panel: &QLPreviewPanel) {
            // SAFETY: clear the unretained reference before releasing the selection.
            unsafe { panel.setDataSource(None) };
            self.detach();
        }
    }

    unsafe impl QLPreviewPanelDataSource for ItinavisPanels {
        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn count(&self, _: Option<&QLPreviewPanel>) -> isize {
            self.ivars().files.borrow().as_ref().map_or(0, |f| f.count() as isize)
        }

        #[unsafe(method_id(previewPanel:previewItemAtIndex:))]
        fn item(&self, _: Option<&QLPreviewPanel>, index: isize) -> Option<Retained<ProtocolObject<dyn QLPreviewItem>>> {
            self.ivars().files.borrow().as_deref().and_then(|files| preview_item(files, index))
        }
    }
);

fn preview_item(
    files: &NSArray<NSURL>,
    index: isize,
) -> Option<Retained<ProtocolObject<dyn QLPreviewItem>>> {
    let i = usize::try_from(index).ok()?;
    (i < files.count()).then(|| ProtocolObject::from_retained(files.objectAtIndex(i)))
}

impl ItinavisPanels {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State::default());
        // SAFETY: superclass initializer with initialized Rust ivars.
        unsafe { msg_send![super(this), init] }
    }

    fn share(&self, host: &Host, files: &NSArray<NSURL>) {
        let previous = self.ivars().picker.take();
        if let Some(previous) = previous {
            previous.close();
        }
        // SAFETY: all items are immutable file URLs conforming to NSPasteboardWriting.
        let picker = unsafe {
            NSSharingServicePicker::initWithItems(
                NSSharingServicePicker::alloc(),
                files.cast_unchecked(),
            )
        };
        picker.setDelegate(Some(ProtocolObject::from_ref(self)));
        self.ivars().picker.replace(Some(picker.clone()));
        let below = if host.view.isFlipped() {
            NSRectEdge::MaxY
        } else {
            NSRectEdge::MinY
        };
        picker.showRelativeToRect_ofView_preferredEdge(host.anchor, &host.view, below);
    }

    fn detach(&self) {
        self.ivars().files.take();
        let host = self.ivars().host.take().and_then(|v| v.load());
        // SAFETY: restore only the live view whose next responder is still
        // this controller. Its original successor belongs to the window.
        unsafe {
            if let Some(view) = host
                && view
                    .nextResponder()
                    .is_some_and(|r| std::ptr::eq(&*r, self.as_super()))
            {
                view.setNextResponder(self.nextResponder().as_deref());
            }
            self.setNextResponder(None);
        }
    }

    fn preview(&self, view: &NSView, files: Files) {
        // SAFETY: on the main thread, temporarily join the view's responder
        // chain without replacing its first responder. AppKit owns the panel.
        unsafe {
            let Some(panel) = QLPreviewPanel::sharedPreviewPanel(self.mtm()) else {
                return;
            };
            self.detach();
            self.ivars().files.replace(Some(files));
            self.ivars().host.replace(Some(Weak::new(view)));
            self.setNextResponder(view.nextResponder().as_deref());
            view.setNextResponder(Some(self));
            panel.updateController();
            panel.makeKeyAndOrderFront(None);
            if panel
                .currentController()
                .is_some_and(|c| std::ptr::eq(&*c, self.as_ref()))
            {
                panel.reloadData();
                panel.setCurrentPreviewItemIndex(0);
            } else {
                self.detach();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn share_anchors_inside_the_source_view_even_at_the_edges() {
        let bounds = NSRect::new(NSPoint::new(12., 30.), NSSize::new(800., 540.));
        let click = NSPoint::new(400.5, 192.);
        assert_eq!(anchor(click, bounds).origin, click);
        assert_eq!(
            anchor(NSPoint::new(-1., 580.), bounds).origin,
            NSPoint::new(12., 569.)
        );
    }

    #[test]
    fn quick_look_uses_the_whole_selection_and_checks_indexes() {
        let files =
            super::super::file_urls(&["/tmp/a.dmg".into(), "/tmp/тест #50%.txt".into()]).unwrap();
        assert!(preview_item(&files, -1).is_none());
        assert!(preview_item(&files, 2).is_none());
        for i in [0, 1] {
            let item = preview_item(&files, i).unwrap();
            // SAFETY: the preview items are actual NSURLs.
            assert_eq!(
                unsafe { item.previewItemURL() }.unwrap(),
                files.objectAtIndex(i as usize)
            );
        }
    }
}
