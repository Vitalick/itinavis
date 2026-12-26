use super::{JournalPermissions, OpenOptions};

impl JournalPermissions for OpenOptions {
    fn journal_permissions(&mut self) {
        // Keep the ACL inherited from the directory chosen by the user.
    }
}
