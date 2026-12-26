use super::{JournalPermissions, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;

impl JournalPermissions for OpenOptions {
    fn journal_permissions(&mut self) {
        self.mode(0o600);
    }
}

#[test]
fn new_recordings_are_private() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let file = super::create(&dir.path().join("session.log")).unwrap();
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
}
