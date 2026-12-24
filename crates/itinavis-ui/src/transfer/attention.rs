//! One native request per window, shared by simultaneous transfer questions.
//! Operation::last_question records the event even when no signal was needed.
use gpui_kit::Window;

#[cfg(windows)]
#[path = "attention/windows.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "attention/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "attention/macos.rs"]
mod platform;

trait WindowAttention: Sized {
    /// None means this window or the desktop does not support a request.
    fn request(window: &Window) -> Option<Self>;
    fn clear(self, window: &Window);
}

#[derive(Default)]
pub(crate) struct Attention(Option<platform::Request>);

impl Attention {
    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(super) fn pending(&self) -> bool {
        self.0.is_some()
    }

    pub(super) fn request(&mut self, window: &Window) {
        if self.0.is_none() && !window.is_window_active() {
            self.0 = platform::Request::request(window);
        }
    }

    pub(crate) fn clear(&mut self, window: &Window) {
        if let Some(request) = self.0.take() {
            request.clear(window);
        }
    }
}
