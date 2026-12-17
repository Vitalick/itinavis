//! Storage for Itinavis preferences, connection profiles and folder bookmarks.

pub mod bookmarks;

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

// Set before opening a window. A running job must never switch profiles when
// another window opens or the process changes its working directory.
static WORKSPACE: OnceLock<PathBuf> = OnceLock::new();

/// Locate the executable that owns the installed plugins.
pub fn installation_exe() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    // macOS can return the archive's launcher symlink outside Itinavis.app.
    #[cfg(target_os = "macos")]
    let exe = exe.canonicalize()?;
    Ok(exe)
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
    if let Some(path) = explicit {
        set_workspace(path)?;
    } else if cfg!(windows)
        && let Some(root) = portable_root(&installation_exe()?)
    {
        set_workspace(root.join("data"))?;
    }
    Ok(())
}

/// Return the data directory beside the portable launcher.
pub fn portable_dir() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = portable_root(&exe)
        .or_else(|| exe.parent())
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(dir.join("data"))
}

#[test]
fn portable_layout_has_one_profile_for_both_executables() {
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
        || (cfg!(windows) && tail.as_os_str().as_encoded_bytes().contains(&b':'))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = installation_dir()?.join("plugins").join(tail);
    if cfg!(windows) && path.extension().is_none() {
        return Ok(path.with_extension("exe"));
    }
    Ok(path)
}

/// Select an isolated data directory before initializing any user settings.
pub fn set_workspace(path: PathBuf) -> io::Result<()> {
    if !path.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if WORKSPACE.get().is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::create_dir_all(&path)?;
    let root = path.canonicalize()?;
    WORKSPACE
        .set(root)
        .map_err(|_| io::ErrorKind::AlreadyExists.into())
}

/// The default profile uses the platform SSH trust file. A custom workspace
/// keeps its own host decisions. Keys and external credentials are never copied.
pub fn workspace() -> Option<&'static Path> {
    WORKSPACE.get().map(PathBuf::as_path)
}

/// Return a file location under the current user's Itinavis configuration directory.
///
/// # Errors
/// Returns an error if the directory is unavailable or the name is not a single file name.
pub fn config_file(name: &str) -> io::Result<PathBuf> {
    if Path::new(name).file_name() != Some(name.as_ref()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if let Some(dir) = workspace() {
        return Ok(dir.join(name));
    }
    let dir = dirs::config_dir().ok_or(io::ErrorKind::NotFound)?;
    Ok(dir.join("Itinavis").join(name))
}

/// Read a JSON configuration file, using the default only for a missing file.
///
/// # Errors
/// Returns file access errors and errors decoding the saved value.
pub fn read_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e),
    }
}

/// Serialize a value before replacing its configuration file.
///
/// # Errors
/// Returns serialization or [file replacement](write_config) errors.
pub fn write_json(path: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    write_config(path, &serde_json::to_vec_pretty(value)?)
}

/// Write and sync a temporary file before replacing the destination in the same directory.
///
/// # Errors
/// Returns an error if the directory, temporary file or replacement cannot be created.
pub fn write_config(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn config_distinguishes_a_missing_file_from_corrupt_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/list.json");
        assert!(read_json::<Vec<String>>(&path).unwrap().is_empty());
        write_json(&path, &["first"]).unwrap();
        write_json(&path, &["сервер"]).unwrap();
        assert_eq!(read_json::<Vec<String>>(&path).unwrap(), ["сервер"]);
        fs::write(&path, "[").unwrap();
        assert!(read_json::<Vec<String>>(&path).is_err());
    }

    #[test]
    fn encoding_errors_preserve_the_previous_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("appearance");
        write_config(&path, b"en\ndark").unwrap();
        let invalid_keys = std::collections::BTreeMap::from([((1, 2), 3)]);
        assert!(write_json(&path, &invalid_keys).is_err());
        assert_eq!(fs::read(path).unwrap(), b"en\ndark");
        assert!(config_file("../other.json").is_err());
    }
}
