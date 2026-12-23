use super::*;

pub(super) struct Native;

fn app_bundle(exe: &Path) -> Option<&Path> {
    let bundle = exe.ancestors().nth(3)?;
    (bundle.extension()? == "app" && exe == bundle.join("Contents/MacOS/itinavis-ui"))
        .then_some(bundle)
}

fn run(command: &mut Command) -> io::Result<()> {
    if command.status()?.success() {
        Ok(())
    } else {
        Err(io::Error::other("Could not install the application bundle"))
    }
}

fn verify_bundle(bundle: &Path) -> io::Result<()> {
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(bundle))
}

fn detach_image(mount: &Path) -> io::Result<()> {
    let mut command = Command::new("/usr/bin/hdiutil");
    command.arg("detach").arg(mount);
    for _ in 0..3 {
        let status = command.status()?;
        if status.success() {
            return Ok(());
        }
        let error = status
            .code()
            .map(io::Error::from_raw_os_error)
            .unwrap_or_else(|| io::Error::other("hdiutil interrupted"));
        if error.kind() != io::ErrorKind::ResourceBusy {
            return Err(error);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    run(&mut command)
}

impl Platform for Native {
    fn detect(exe: &Path) -> Option<Installation> {
        let bundle = app_bundle(exe)?;
        if std::env::consts::ARCH != "aarch64"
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

    fn validate_profile(
        target: &Installation,
        workspace: Option<&Path>,
    ) -> Result<(), &'static str> {
        let bundle = app_bundle(&target.launcher).ok_or("update.unsupported")?;
        // A previous --portable launch can leave a profile in the bundle even
        // when this process uses an external workspace.
        let portable = target.launcher.with_file_name("data");
        if workspace.is_some_and(|path| path.starts_with(bundle))
            || portable.try_exists().map_err(|_| "update.install_error")?
        {
            return Err("update.profile_in_bundle");
        }
        Ok(())
    }

    fn install(target: &Installation, package: &Path) -> io::Result<()> {
        let bundle = app_bundle(&target.launcher).ok_or(io::ErrorKind::InvalidInput)?;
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
        let detach = detach_image(mount.path());
        if detach.is_err() {
            let _ = mount.keep();
        }
        copy?;
        detach?;
        verify_bundle(&next)?;
        if !next.join("Contents/MacOS/itinavis-ui").is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Do not discard files added to the installed bundle, including a
        // custom workspace that is no longer active.
        verify_bundle(bundle)?;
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

#[test]
fn protects_active_and_inactive_profiles_inside_the_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("My Files.app");
    let target = Installation {
        launcher: bundle.join("Contents/MacOS/itinavis-ui"),
        suffix: "aarch64-apple-darwin.dmg",
    };
    let external = dir.path().join("My Files.app data");
    Native::validate_profile(&target, None).unwrap();
    Native::validate_profile(&target, Some(&external)).unwrap();
    assert_eq!(
        Native::validate_profile(&target, Some(&bundle.join("custom"))),
        Err("update.profile_in_bundle")
    );
    fs::create_dir_all(target.launcher.with_file_name("data")).unwrap();
    assert_eq!(
        Native::validate_profile(&target, Some(&external)),
        Err("update.profile_in_bundle")
    );
}
