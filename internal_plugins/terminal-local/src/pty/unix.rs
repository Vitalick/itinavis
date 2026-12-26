use super::{LocalPty, MasterPty};

pub(super) struct UnixPty;

impl LocalPty for UnixPty {
    const REPAINTS_ON_RESIZE: bool = false;

    fn hang_up(master: &dyn MasterPty) {
        if let Some(pid) = master.process_group_leader().filter(|pid| *pid > 1) {
            // SAFETY: the foreground group belongs to our still-open PTY.
            unsafe {
                libc::kill(-pid, libc::SIGHUP);
            }
        }
    }
}
