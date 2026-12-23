use super::{installation_exe, portable_root};
use std::{
    io,
    path::{Path, PathBuf},
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Native;
#[cfg(not(target_os = "macos"))]
mod standard;
#[cfg(not(target_os = "macos"))]
use standard::Native;

trait PortableProfile {
    fn directory(exe: &Path) -> io::Result<PathBuf>;
}

fn beside_launcher(exe: &Path) -> io::Result<PathBuf> {
    let dir = portable_root(exe)
        .or_else(|| exe.parent())
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(dir.join("data"))
}

/// Select the same portable profile for the desktop app and CLI.
/// On macOS this also moves legacy data out of the signed app after backing it up.
pub fn portable_dir() -> io::Result<PathBuf> {
    Native::directory(&installation_exe()?)
}

#[test]
fn unpackaged_launchers_share_the_adjacent_data_directory() {
    let dir = tempfile::tempdir().unwrap();
    for launcher in ["itinavis-ui", "itinavis-cli"] {
        assert_eq!(
            Native::directory(&dir.path().join(launcher)).unwrap(),
            dir.path().join("data")
        );
    }
}
