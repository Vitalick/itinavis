use super::*;

pub(in crate::batch) struct Native;
impl RenamePlatform for Native {
    const FOLD_CASE: bool = cfg!(target_os = "macos");

    fn name_length(value: &str) -> usize {
        value.len()
    }

    fn accepts_editor(_: &Path) -> bool {
        true
    }

    fn editor_directory() -> io::Result<tempfile::TempDir> {
        use std::{fs::Permissions, os::unix::fs::PermissionsExt};

        tempfile::Builder::new()
            .prefix("itinavis-")
            .permissions(Permissions::from_mode(0o700))
            .tempdir()
    }
}
