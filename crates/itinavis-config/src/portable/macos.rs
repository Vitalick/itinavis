use super::*;
use std::{fs, os::unix::fs::DirBuilderExt, process::Command};

pub(super) struct Native;

impl PortableProfile for Native {
    // The archive launcher may be a symlink outside Itinavis.app.
    fn executable() -> io::Result<PathBuf> {
        std::env::current_exe()?.canonicalize()
    }

    fn directory(exe: &Path) -> io::Result<PathBuf> {
        let Some(bundle) = exe.ancestors().nth(3).filter(|path| {
            path.extension().is_some_and(|ext| ext == "app")
                && exe.parent() == Some(path.join("Contents/MacOS").as_path())
        }) else {
            return beside_launcher(exe);
        };
        let mut name = bundle
            .file_stem()
            .ok_or(io::ErrorKind::InvalidInput)?
            .to_owned();
        name.push(" Data");
        let destination = bundle.with_file_name(name);
        let legacy = exe.with_file_name("data");
        if legacy.try_exists()? || legacy.is_symlink() {
            // Never silently switch an existing user to another or empty profile.
            // The updater still protects any profile left inside the bundle.
            if migrate(&legacy, &destination).is_err() {
                return Ok(legacy);
            }
        } else if destination.is_symlink() {
            return Err(io::ErrorKind::InvalidInput.into());
        } else if !destination.try_exists()? {
            fs::DirBuilder::new().mode(0o700).create(&destination)?;
        }
        Ok(destination)
    }
}

// Relocating a relative link can silently change which data it points to.
fn check_contents(path: &Path) -> io::Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            check_contents(&entry.path())?;
        } else if !kind.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(())
}

fn migrate(legacy: &Path, destination: &Path) -> io::Result<()> {
    if destination.try_exists()? || destination.is_symlink() || !legacy.symlink_metadata()?.is_dir()
    {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    check_contents(legacy)?;
    let parent = destination.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let backup = tempfile::Builder::new()
        .prefix("Itinavis Backup-")
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir_in(parent)?;
    let copy = backup.path().join("data");
    for command in [
        Command::new("/usr/bin/ditto").arg(legacy).arg(&copy),
        Command::new("/usr/bin/diff")
            .args(["-q", "-r"])
            .arg(legacy)
            .arg(&copy),
    ] {
        if !command.output()?.status.success() {
            return Err(io::Error::other("Portable profile backup failed"));
        }
    }
    if destination.try_exists()? || destination.is_symlink() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(legacy, destination)?;
    let _ = backup.keep();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_profile_is_private_and_never_touches_the_app() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("Itinavis.app/Contents/MacOS");
        let profile = Native::directory(&bin.join("itinavis-cli")).unwrap();
        assert_eq!(profile, dir.path().join("Itinavis Data"));
        assert_eq!(profile.metadata().unwrap().permissions().mode() & 0o077, 0);
        assert!(!bin.exists());
        assert_eq!(
            Native::directory(&bin.join("itinavis-ui")).unwrap(),
            profile
        );
    }

    #[test]
    fn a_profile_that_cannot_be_copied_safely_stays_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("Itinavis.app/Contents/MacOS");
        let data = bin.join("data");
        fs::create_dir_all(&data).unwrap();
        std::os::unix::fs::symlink("../other", data.join("shared")).unwrap();
        assert_eq!(Native::directory(&bin.join("itinavis-ui")).unwrap(), data);
        assert!(data.join("shared").is_symlink());
        assert!(!dir.path().join("Itinavis Data").exists());
    }

    #[test]
    fn portable_profile_survives_bundle_replacement_with_an_independent_backup() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("My Files.app");
        let bin = bundle.join("Contents/MacOS");
        let data = bin.join("data");
        fs::create_dir_all(data.join("connections")).unwrap();
        fs::write(data.join("connections/server"), b"original").unwrap();
        fs::write(data.join("appearance"), b"ru").unwrap();
        let profile = Native::directory(&bin.join("itinavis-ui")).unwrap();
        assert_eq!(profile, dir.path().join("My Files Data"));
        assert!(!data.exists());
        fs::remove_dir_all(&bundle).unwrap();
        assert_eq!(
            Native::directory(&bin.join("itinavis-cli")).unwrap(),
            profile
        );
        assert_eq!(fs::read(profile.join("appearance")).unwrap(), b"ru");
        fs::write(profile.join("connections/server"), b"changed").unwrap();
        let backup = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.join("data").is_dir())
            .unwrap();
        assert_eq!(
            fs::read(backup.join("data/connections/server")).unwrap(),
            b"original"
        );
    }

    #[test]
    fn distinct_profiles_are_never_merged_or_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("Itinavis.app/Contents/MacOS");
        let data = bin.join("data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("appearance"), b"ru").unwrap();
        let other = dir.path().join("Itinavis Data");
        fs::create_dir(&other).unwrap();
        fs::write(other.join("appearance"), b"en").unwrap();
        assert_eq!(Native::directory(&bin.join("itinavis-cli")).unwrap(), data);
        assert_eq!(fs::read(data.join("appearance")).unwrap(), b"ru");
        assert_eq!(fs::read(other.join("appearance")).unwrap(), b"en");
    }
}
