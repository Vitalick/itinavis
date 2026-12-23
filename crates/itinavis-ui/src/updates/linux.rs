use super::*;
use std::os::unix::fs::PermissionsExt;

pub(super) struct Native;

impl Platform for Native {
    fn restart(app: &mut Command, _directory: &Path) {
        // The type-2 runtime consumes this argument before launching AppRun.
        // Keep the same launch mode on systems without FUSE.
        if std::env::var_os("APPDIR")
            .map(PathBuf::from)
            .is_some_and(|mount| {
                mount
                    .file_name()
                    .is_some_and(|name| name.as_encoded_bytes().starts_with(b"appimage_extracted_"))
            })
        {
            app.arg("--appimage-extract-and-run");
        }
    }

    fn detect(exe: &Path) -> Option<Installation> {
        let launcher = PathBuf::from(std::env::var_os("APPIMAGE")?);
        let mount = PathBuf::from(std::env::var_os("APPDIR")?);
        if !launcher.is_absolute()
            || !launcher.is_file()
            || (exe != launcher && exe != mount.join("usr/bin/itinavis-ui"))
        {
            return None;
        }
        let suffix = match std::env::consts::ARCH {
            "x86_64" => "x86_64-unknown-linux-gnu.AppImage",
            "aarch64" => "aarch64-unknown-linux-gnu.AppImage",
            _ => return None,
        };
        Some(Installation { launcher, suffix })
    }

    fn install(target: &Installation, package: &Path) -> io::Result<()> {
        let path = &target.launcher;
        let metadata = path.symlink_metadata()?;
        if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // Downloads may live on a different filesystem. Only the final rename
        // changes the installed image and it must be on the same filesystem.
        let mut next =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        io::copy(&mut File::open(package)?, &mut next)?;
        next.as_file().set_permissions(fs::Permissions::from_mode(
            metadata.permissions().mode() & 0o777,
        ))?;
        next.as_file().sync_all()?;
        next.persist(path)?;
        Ok(())
    }
}

#[test]
fn replaces_custom_appimage_and_keeps_permissions_and_profile() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = dir.path().join("My Files.AppImage");
    let profile = dir.path().join("appearance");
    fs::write(&launcher, "old").unwrap();
    fs::write(&profile, "settings").unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o751)).unwrap();
    let target = Installation {
        launcher: launcher.clone(),
        suffix: "AppImage",
    };
    let package = dir.path().join("download");
    assert!(Native::install(&target, &package).is_err());
    assert_eq!(fs::read(&launcher).unwrap(), b"old");
    fs::write(&package, "new").unwrap();
    Native::install(&target, &package).unwrap();
    assert_eq!(fs::read(&launcher).unwrap(), b"new");
    assert_eq!(
        fs::metadata(launcher).unwrap().permissions().mode() & 0o777,
        0o751
    );
    assert_eq!(fs::read(profile).unwrap(), b"settings");
}
