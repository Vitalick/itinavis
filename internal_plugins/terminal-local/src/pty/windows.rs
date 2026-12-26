use super::{LocalPty, MasterPty};

pub(super) struct ConPty;

impl LocalPty for ConPty {
    const REPAINTS_ON_RESIZE: bool = true;

    fn hang_up(_: &dyn MasterPty) {
        // ConPTY has no foreground group to signal before killing the child.
    }
}
