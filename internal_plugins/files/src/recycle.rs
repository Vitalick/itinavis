use std::{io, path::Path};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

pub(crate) struct SystemTrash;

pub(crate) trait RecycleBin {
    const SUPPORTED: bool = true;
    fn recycle(path: &Path) -> io::Result<()>;
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
impl RecycleBin for SystemTrash {
    const SUPPORTED: bool = false;

    fn recycle(_path: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::{FileSource, LocalFiles};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::{env, ffi::OsStr, fs, os::unix::fs::DirBuilderExt, path::PathBuf};

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn home() -> io::Result<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::ErrorKind::Unsupported.into())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn ensure(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)?;
    if !fs::symlink_metadata(dir)?.is_dir() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn move_to_trash(
    path: &Path,
    files: &Path,
    prepare_info: impl Fn(&Path, &OsStr) -> io::Result<Option<PathBuf>>,
) -> io::Result<()> {
    ensure(files)?;
    let source = fs::canonicalize(path)?;
    if files.canonicalize()?.starts_with(&source) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let base = source.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    for index in 0u64.. {
        let mut name = base.to_owned();
        if index > 0 {
            name.push(format!(".{index}"));
        }
        let target = files.join(&name);
        if target.try_exists()? {
            continue;
        }

        let info = match prepare_info(&source, &name) {
            Ok(info) => info,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        // A cross-device rename fails without changing the source. Never fall back to unlink.
        match LocalFiles.rename_new(path, &target) {
            Ok(()) => return Ok(()),
            Err(error) => {
                if let Some(info) = info {
                    let _ = fs::remove_file(info);
                }
                if error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(error);
                }
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[test]
fn trash_keeps_occupied_names_and_retries_info_collisions() {
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path().join("files");
    let source = dir.path().join("note");
    fs::create_dir(&files).unwrap();
    fs::write(&source, "new").unwrap();
    fs::write(files.join("note"), "old").unwrap();
    move_to_trash(&source, &files, |_, name| {
        if name == "note.1" {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        Ok(None)
    })
    .unwrap();
    assert!(!source.exists());
    assert_eq!(fs::read(files.join("note")).unwrap(), b"old");
    assert_eq!(fs::read(files.join("note.2")).unwrap(), b"new");
}
