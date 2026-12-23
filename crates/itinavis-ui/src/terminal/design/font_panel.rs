//! An open panel belongs to its editor. Dropping the handle disconnects the target.
use super::Design;
use async_channel::Sender;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Platform;
#[cfg(not(target_os = "macos"))]
mod unsupported;
#[cfg(not(target_os = "macos"))]
use unsupported::Platform;

pub(super) struct Choice {
    pub family: String,
    pub size: u16,
    pub weight: u16,
    pub italic: bool,
}

trait FontPanel: Sized {
    const AVAILABLE: bool;
    fn show(current: &Design, changes: Sender<Choice>) -> Option<Self>;
}

pub(super) const AVAILABLE: bool = Platform::AVAILABLE;
pub(super) type Panel = Platform;

pub(super) fn open(current: &Design, changes: Sender<Choice>) -> Option<Panel> {
    Platform::show(current, changes)
}
