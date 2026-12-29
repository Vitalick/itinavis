//! AppKit normally dispatches reopening to the application delegate. GPUI
//! forwards it only when no windows are visible, so handle the reopen event itself.
use super::*;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::AnyObject, sel,
};
use objc2_foundation::{NSAppleEventManager, NSObject, NSObjectProtocol};

const CORE: u32 = u32::from_be_bytes(*b"aevt");
const REOPEN: u32 = u32::from_be_bytes(*b"rapp");

define_class!(
    // SAFETY: AppKit delivers this selector on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Sender<Open>]
    struct ItinavisReopen;

    unsafe impl NSObjectProtocol for ItinavisReopen {}
    impl ItinavisReopen {
        #[unsafe(method(reopen:withReplyEvent:))]
        fn reopen(&self, _event: &AnyObject, _reply: Option<&AnyObject>) {
            let _ = self.ivars().try_send(Open::Empty);
        }
    }
);

struct ReopenHandler {
    _target: Retained<ItinavisReopen>,
}
impl Global for ReopenHandler {}

pub(super) fn watch_reopen(sender: Sender<Open>, cx: &mut App) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let target = ItinavisReopen::alloc(mtm).set_ivars(sender);
    // SAFETY: initialize NSObject once and keep the target alive until the handler is removed.
    let target: Retained<ItinavisReopen> = unsafe { msg_send![super(target), init] };
    // SAFETY: the registered selector accepts the event and reply descriptors.
    unsafe {
        NSAppleEventManager::sharedAppleEventManager()
            .setEventHandler_andSelector_forEventClass_andEventID(
                &target,
                sel!(reopen:withReplyEvent:),
                CORE,
                REOPEN,
            );
    }
    cx.set_global(ReopenHandler { _target: target });
}

impl Drop for ReopenHandler {
    fn drop(&mut self) {
        NSAppleEventManager::sharedAppleEventManager()
            .removeEventHandlerForEventClass_andEventID(CORE, REOPEN);
    }
}
