use super::*;
use std::os::unix::{
    ffi::{OsStrExt, OsStringExt},
    fs::PermissionsExt,
};

pub(super) struct Native;

impl DesktopInstance for Native {
    fn socket_root() -> io::Result<PathBuf> {
        // macOS TMPDIR can already consume most of sockaddr_un.sun_path.
        Ok(PathBuf::from("/tmp"))
    }

    fn secure_directory(builder: &mut tempfile::Builder<'_, '_>) {
        builder.permissions(fs::Permissions::from_mode(0o700));
    }

    fn folder_bytes(folder: &Path) -> Vec<u8> {
        folder.as_os_str().as_bytes().to_vec()
    }

    fn folder(bytes: Vec<u8>) -> io::Result<PathBuf> {
        if bytes.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(std::ffi::OsString::from_vec(bytes).into())
    }

    #[cfg(target_os = "macos")]
    fn watch_reopen(sender: Sender<Open>, cx: &mut App) {
        macos::watch_reopen(sender, cx);
    }
}
