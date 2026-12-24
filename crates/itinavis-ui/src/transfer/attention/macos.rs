use super::{Window, WindowAttention};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSRequestUserAttentionType};

pub(super) struct Request(isize);

impl WindowAttention for Request {
    fn request(_: &Window) -> Option<Self> {
        let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
        if app.isActive() {
            return None;
        }
        Some(Self(app.requestUserAttention(
            NSRequestUserAttentionType::InformationalRequest,
        )))
    }

    fn clear(self, _: &Window) {
        drop(self);
    }
}

// AppKit requests belong to the application, so also retire the token if the
// workspace is closed before the user answers.
impl Drop for Request {
    fn drop(&mut self) {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).cancelUserAttentionRequest(self.0);
        }
    }
}
