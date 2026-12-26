use super::set_workspace;
use std::{
    io,
    path::{Path, PathBuf},
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Native;
#[cfg(not(any(windows, target_os = "macos")))]
mod standard;
#[cfg(not(any(windows, target_os = "macos")))]
use standard::Native;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Native;

trait PortableProfile {
    fn executable() -> io::Result<PathBuf> {
        std::env::current_exe()
    }

    fn automatic_workspace() -> io::Result<Option<PathBuf>> {
        Ok(None)
    }

    fn valid_plugin_tail(_tail: &Path) -> bool {
        true
    }

    fn plugin_executable(path: PathBuf) -> PathBuf {
        path
    }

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

/// Locate the executable that owns the installed plugins.
pub fn installation_exe() -> io::Result<PathBuf> {
    Native::executable()
}

// The portable ZIP has one visible launcher and a self-contained app folder.
// Both executables must resolve the same profile, even from a different cwd.
fn portable_root(exe: &Path) -> Option<&Path> {
    let dir = exe.parent()?;
    let root = if exe.ends_with("Itinavis.exe") {
        dir
    } else if exe.ends_with("app/itinavis-cli.exe") {
        dir.parent()?
    } else {
        return None;
    };
    (root.join("Itinavis.exe").is_file() && root.join("app/itinavis-cli.exe").is_file())
        .then_some(root)
}

/// Directory containing the plugins folder of this distribution.
pub fn installation_dir() -> io::Result<PathBuf> {
    let exe = installation_exe()?;
    if let Some(root) = portable_root(&exe) {
        return Ok(root.join("app"));
    }
    Ok(exe.parent().ok_or(io::ErrorKind::NotFound)?.to_owned())
}

/// Use the ZIP's data directory unless the caller chose a workspace.
pub fn configure_workspace(explicit: Option<PathBuf>) -> io::Result<()> {
    if let Some(path) = match explicit {
        Some(path) => Some(path),
        None => Native::automatic_workspace()?,
    } {
        set_workspace(path)?;
    }
    Ok(())
}

#[test]
fn portable_layout_has_one_profile_for_both_executables() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let ui = root.join("Itinavis.exe");
    let cli = root.join("app/itinavis-cli.exe");
    fs::create_dir(root.join("app")).unwrap();
    fs::write(&cli, []).unwrap();
    assert_eq!(portable_root(&cli), None);
    fs::write(&ui, []).unwrap();
    assert_eq!(portable_root(&ui), Some(root));
    assert_eq!(portable_root(&cli), Some(root));
    assert_eq!(portable_root(&root.join("itinavis-ui.exe")), None);
}

/// Resolve an explicitly selected plugin independently of the working directory.
/// An external program keeps its absolute path. Portable paths must start with
/// `plugins/` and name an executable under the application directory.
pub fn plugin_path(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    let tail = path
        .strip_prefix("plugins")
        .map_err(|_| io::ErrorKind::InvalidInput)?;
    if tail.file_name().is_none()
        || !tail
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        || !Native::valid_plugin_tail(tail)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = installation_dir()?.join("plugins").join(tail);
    Ok(Native::plugin_executable(path))
}

#[test]
fn plugin_paths_are_explicit_and_relative_only_to_the_app() {
    let exe = std::env::current_exe().unwrap();
    let name = format!("sample{}", std::env::consts::EXE_SUFFIX);
    let expected = exe.with_file_name("plugins").join("tools").join(&name);
    assert_eq!(
        plugin_path(Path::new("plugins/tools/sample")).unwrap(),
        expected
    );
    assert_eq!(
        plugin_path(&Path::new("plugins/tools").join(&name)).unwrap(),
        expected
    );
    assert_eq!(plugin_path(&exe).unwrap(), exe);
    for invalid in [
        "",
        "plugins",
        "plugins/",
        "viewer",
        "./plugins/tools",
        "plugins/../app",
        "plugins/tools/../../app",
    ] {
        assert!(plugin_path(Path::new(invalid)).is_err(), "{invalid}");
    }
    #[cfg(windows)]
    for invalid in [
        r"plugins\..\app.exe",
        "plugins/C:/app.exe",
        "plugins/app:stream.exe",
    ] {
        assert!(plugin_path(Path::new(invalid)).is_err(), "{invalid}");
    }
}
