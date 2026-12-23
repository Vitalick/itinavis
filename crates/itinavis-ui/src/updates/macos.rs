use super::*;

pub(super) struct Native;

fn run(command: &mut Command) -> io::Result<()> {
    if command.status()?.success() {
        Ok(())
    } else {
        Err(io::Error::other("Could not install the application bundle"))
    }
}

impl Platform for Native {
    fn detect(exe: &Path) -> Option<Installation> {
        let bundle = exe.ancestors().nth(3)?;
        if std::env::consts::ARCH != "aarch64"
            || bundle.extension()? != "app"
            || exe != bundle.join("Contents/MacOS/itinavis-ui")
            || bundle.starts_with("/Volumes")
            || !bundle.join("Contents/Info.plist").is_file()
        {
            return None;
        }
        Some(Installation {
            launcher: exe.into(),
            suffix: "aarch64-apple-darwin.dmg",
        })
    }

    fn install(target: &Installation, package: &Path) -> io::Result<()> {
        let bundle = target
            .launcher
            .ancestors()
            .nth(3)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let stage = tempfile::tempdir_in(bundle.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let mount = tempfile::tempdir()?;
        run(Command::new("/usr/bin/hdiutil")
            .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
            .arg(mount.path())
            .arg(package))?;
        let next = stage.path().join("Itinavis.app");
        let copy = run(Command::new("/usr/bin/ditto")
            .arg(mount.path().join("Itinavis.app"))
            .arg(&next));
        let detach = run(Command::new("/usr/bin/hdiutil")
            .arg("detach")
            .arg(mount.path()));
        if detach.is_err() {
            let _ = mount.keep();
        }
        copy?;
        detach?;
        run(Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&next))?;
        if !next.join("Contents/MacOS/itinavis-ui").is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let old = stage.path().join("Previous.app");
        fs::rename(bundle, &old)?;
        if let Err(error) = fs::rename(next, bundle) {
            if fs::rename(old, bundle).is_err() {
                let _ = stage.keep();
            }
            return Err(error);
        }
        Ok(())
    }
}
