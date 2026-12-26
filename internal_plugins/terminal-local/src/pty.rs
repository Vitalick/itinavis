use portable_pty::MasterPty;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix::UnixPty as Platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::ConPty as Platform;

trait LocalPty {
    const REPAINTS_ON_RESIZE: bool;
    /// Notify the foreground group before the session worker kills its child.
    fn hang_up(master: &dyn MasterPty);
}

pub(super) const REPAINTS_ON_RESIZE: bool = Platform::REPAINTS_ON_RESIZE;

pub(super) fn hang_up(master: &dyn MasterPty) {
    Platform::hang_up(master);
}
