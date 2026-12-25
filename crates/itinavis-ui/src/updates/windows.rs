use super::*;
use std::{
    ffi::OsString,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
        io::AsRawHandle,
        process::CommandExt,
    },
};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::{
        SystemInformation::GetSystemDirectoryW,
        Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
    },
};

pub(super) struct Native;
const PORTABLE: &str = "x86_64-pc-windows-msvc.portable.zip";
const MSI: &str = "x86_64-pc-windows-msvc.msi";
const HELPER: &str = "itinavis-update.exe";
const RUNTIME: &str = "vcruntime140.dll";
const CLEANUP: &str = "ITINAVIS_UPDATE_CLEANUP";

fn msi_machine(folder: &Path) -> Option<bool> {
    let path = folder.canonicalize().ok()?;
    [(CURRENT_USER, false), (LOCAL_MACHINE, true)]
        .into_iter()
        .find_map(|(root, machine)| {
            let registered = root
                .open(r"Software\Itinavis")
                .ok()?
                .get_string("InstallFolder")
                .ok()?;
            (Path::new(&registered).canonicalize().ok()? == path).then_some(machine)
        })
}

fn system_installer() -> io::Result<PathBuf> {
    // Resolve the executable independently of the caller's environment and PATH.
    let mut buffer = [0; 512];
    // SAFETY: the length is in UTF-16 units and covers the writable array.
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if len == 0 {
        return Err(io::Error::last_os_error());
    }
    if len >= buffer.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..len])).join("msiexec.exe"))
}

fn msi_parameters(package: &Path, machine: bool) -> io::Result<OsString> {
    if !package.is_absolute()
        || !package
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("msi"))
        || package
            .as_os_str()
            .encode_wide()
            .any(|c| matches!(c, 0 | 34))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut parameters = OsString::from("/i \"");
    parameters.push(package);
    // A trailing empty MSIINSTALLPERUSER= consumes CURRENTDIRECTORY and
    // fails with 1639 for paths containing spaces.
    parameters.push(if machine {
        "\" /qb! /norestart ALLUSERS=1"
    } else {
        "\" /qb! /norestart ALLUSERS=2 MSIINSTALLPERUSER=1"
    });
    Ok(parameters)
}

fn run_msi(package: &Path, machine: bool) -> io::Result<u32> {
    let exe = system_installer()?;
    let parameters = msi_parameters(package, machine)?;
    if !machine {
        return Command::new(exe)
            .raw_arg(parameters)
            .creation_flags(0x08000000)
            .status()?
            .code()
            .map(|code| code as u32)
            .ok_or_else(|| io::ErrorKind::UnexpectedEof.into());
    }
    // Keep the worker (and the restarted application) at the original level.
    // Declining consent returns an error to Job::apply, which reopens the old version.
    let process = crate::administrator::windows::launch_elevated(&exe, &parameters, 0)?;
    let mut code = 0;
    // SAFETY: the owned process handle outlives both calls and code is writable.
    unsafe {
        if WaitForSingleObject(process.as_raw_handle(), INFINITE) != WAIT_OBJECT_0
            || GetExitCodeProcess(process.as_raw_handle(), &mut code) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(code)
}

impl Platform for Native {
    fn detect(exe: &Path) -> Option<Installation> {
        if std::env::consts::ARCH != "x86_64" || !exe.is_file() {
            return None;
        }
        let folder = exe.parent()?;
        let suffix =
            if exe.ends_with("Itinavis.exe") && folder.join("app/itinavis-cli.exe").is_file() {
                PORTABLE
            } else if exe.ends_with("itinavis-ui.exe") && msi_machine(folder).is_some() {
                MSI
            } else {
                return None;
            };
        Some(Installation {
            launcher: exe.into(),
            suffix,
        })
    }

    fn helper(directory: &Path) -> io::Result<PathBuf> {
        let path = directory.join(HELPER);
        let exe = std::env::current_exe()?;
        if exe.ends_with("Itinavis.exe") {
            fs::copy(exe.with_file_name(RUNTIME), directory.join(RUNTIME))?;
        }
        fs::copy(exe, &path)?;
        Ok(path)
    }

    fn cleanup() {
        let Some(dir) = std::env::var_os(CLEANUP).map(PathBuf::from) else {
            return;
        };
        if !is_download_dir(&dir) || !plain_dir(&dir) {
            return;
        }
        // Windows holds the updater image open until the worker has exited.
        std::thread::spawn(move || {
            for _ in 0..50 {
                if fs::remove_file(dir.join(HELPER)).is_ok() {
                    let _ = fs::remove_file(dir.join(RUNTIME));
                    let _ = fs::remove_dir(dir);
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }

    fn restart(app: &mut Command, directory: &Path) {
        app.env(CLEANUP, directory);
    }

    fn install(target: &Installation, package: &Path) -> io::Result<()> {
        let root = target
            .launcher
            .parent()
            .ok_or(io::ErrorKind::InvalidInput)?;
        if target.suffix == PORTABLE {
            return portable(root, package);
        }
        let machine = msi_machine(root).ok_or(io::ErrorKind::NotFound)?;
        let result = run_msi(package, machine)?;
        if matches!(result, 0 | 3010) {
            Ok(())
        } else {
            Err(io::Error::other(format!("Windows Installer {result}")))
        }
    }
}

fn plain_dir(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}

fn portable(root: &Path, package: &Path) -> io::Result<()> {
    for subdir in ["app", "app/plugins"] {
        let folder = root.join(subdir);
        if folder.try_exists()? && !plain_dir(&folder) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    let stage = tempfile::tempdir_in(root)?;
    let mut zip = zip::ZipArchive::new(File::open(package)?)?;
    let mut files = std::collections::BTreeSet::new();
    for index in 0..zip.len() {
        let mut file = zip.by_index(index)?;
        let name = file
            .name()
            .strip_prefix("Itinavis/")
            .ok_or(io::ErrorKind::InvalidData)?;
        let plugin = name.strip_prefix("app/plugins/").is_some_and(|id| {
            id.ends_with(".dll")
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        });
        if !plugin
            && !matches!(
                name,
                "Itinavis.exe"
                    | "vcruntime140.dll"
                    | "app/vcruntime140.dll"
                    | "app/itinavis-cli.exe"
                    | "app/LICENSE"
                    | "app/ThirdPartyNotices.txt"
            )
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if !files.insert(name.to_owned()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let path = stage.path().join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        io::copy(&mut file, &mut File::create_new(path)?)?;
    }
    if !files.contains("Itinavis.exe") || !files.contains("app/itinavis-cli.exe") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // Move only packaged files. Profiles, third-party plugins and other
    // user-created files are never moved, even during rollback.
    let mut replaced = Vec::new();
    for (index, name) in files.into_iter().enumerate() {
        let dest = root.join(&name);
        let result = (|| {
            fs::create_dir_all(dest.parent().unwrap())?;
            let backup = if dest.try_exists()? {
                if !dest.symlink_metadata()?.is_file() {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                let backup = stage.path().join(index.to_string());
                fs::rename(&dest, &backup)?;
                Some(backup)
            } else {
                None
            };
            replaced.push((dest.clone(), backup));
            fs::rename(stage.path().join(name), dest)
        })();
        if let Err(error) = result {
            let mut rollback_failed = false;
            for (dest, backup) in replaced.into_iter().rev() {
                if let Some(old) = backup {
                    rollback_failed |= fs::rename(old, dest).is_err();
                } else {
                    let _ = fs::remove_file(dest);
                }
            }
            if rollback_failed {
                let _ = stage.keep();
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    #[test]
    fn msi_update_keeps_the_scope_and_passes_the_package_as_one_argument() {
        let package = r"C:\Test User\Обновление Itinavis.msi";
        let exe = system_installer().unwrap();
        assert!(exe.is_absolute() && exe.is_file() && exe.ends_with("msiexec.exe"));
        for (machine, properties) in [
            (true, "ALLUSERS=1"),
            (false, "ALLUSERS=2 MSIINSTALLPERUSER=1"),
        ] {
            assert_eq!(
                msi_parameters(Path::new(package), machine).unwrap(),
                OsString::from(format!("/i \"{package}\" /qb! /norestart {properties}"))
            );
        }
        for invalid in ["relative.msi", "C:\\a\0b.msi", "C:\\a\" b.msi", "C:\\dir\\"] {
            assert!(msi_parameters(Path::new(invalid), true).is_err());
        }
    }

    #[test]
    fn portable_update_rejects_profile_entries_and_rolls_back_locked_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let package = root.join("download.zip");
        let ui = root.join("Itinavis.exe");
        let cli = root.join("app/itinavis-cli.exe");
        fs::create_dir(root.join("app")).unwrap();
        fs::write(&ui, "old").unwrap();
        fs::write(&cli, "old").unwrap();
        fs::create_dir(root.join("data")).unwrap();
        fs::write(root.join("data/profile"), "keep").unwrap();
        for bad in [true, false] {
            let mut archive = zip::ZipWriter::new(File::create(&package).unwrap());
            for name in ["Itinavis.exe", "app/itinavis-cli.exe", "data/profile"] {
                if !bad && name == "data/profile" {
                    continue;
                }
                archive
                    .start_file(format!("Itinavis/{name}"), SimpleFileOptions::default())
                    .unwrap();
                archive.write_all(b"new").unwrap();
            }
            archive.finish().unwrap();
            if bad {
                assert!(portable(root, &package).is_err());
            } else {
                use std::os::windows::fs::OpenOptionsExt;
                let locked = File::options().read(true).share_mode(0).open(&cli).unwrap();
                assert!(portable(root, &package).is_err());
                assert_eq!(fs::read(&ui).unwrap(), b"old");
                drop(locked);
                portable(root, &package).unwrap();
                assert_eq!(fs::read(&cli).unwrap(), b"new");
                assert_eq!(fs::read(&ui).unwrap(), b"new");
            }
            assert_eq!(fs::read(root.join("data/profile")).unwrap(), b"keep");
        }
    }
}
