use crate::{Entry, EntryMetadata, Kind};
use std::{fs, io, path::Path};

#[cfg(unix)]
pub(crate) fn identity(path: &Path) -> io::Result<u128> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path)?;
    Ok((u128::from(meta.dev()) << 64) | u128::from(meta.ino()))
}

#[cfg(windows)]
pub(crate) fn identity(path: &Path) -> io::Result<u128> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    let handle = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    handle_id(&handle, false)
}

#[cfg(windows)]
pub(super) fn handle_id(handle: &fs::File, staging: bool) -> io::Result<u128> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the live file handle and an initialized output buffer are valid during this call.
    if unsafe { GetFileInformationByHandle(handle.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if staging
        && (info.nNumberOfLinks != 1 || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((u128::from(info.dwVolumeSerialNumber) << 64)
        | (u128::from(info.nFileIndexHigh) << 32)
        | u128::from(info.nFileIndexLow))
}

#[cfg(unix)]
pub(super) fn handle_id(handle: &fs::File, _: bool) -> io::Result<u128> {
    use std::os::unix::fs::MetadataExt;
    let m = handle.metadata()?;
    if !m.is_file() || m.nlink() != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((u128::from(m.dev()) << 64) | u128::from(m.ino()))
}

pub(crate) fn info(path: &Path) -> io::Result<Option<Entry>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    #[cfg(windows)]
    let link = {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let link = meta.is_symlink();
    let kind = if link {
        Kind::Other
    } else if meta.is_file() {
        Kind::File
    } else if meta.is_dir() {
        Kind::Folder
    } else {
        Kind::Other
    };
    let size = (kind == Kind::File).then_some(meta.len());
    #[cfg(windows)]
    let mut entry = Entry::windows(path.into(), kind, size, Some(&meta));
    #[cfg(not(windows))]
    let mut entry = Entry::posix(path.into(), kind, size);
    entry.attach_metadata(&meta);
    Ok(Some(entry))
}

pub(crate) fn set_info(
    path: &Path,
    info: &EntryMetadata,
    time: bool,
    attrs: bool,
) -> io::Result<()> {
    if time && let Some(modified) = info.modified {
        let mut options = fs::OpenOptions::new();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
            };
            options
                .access_mode(FILE_WRITE_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        }
        #[cfg(not(windows))]
        options.read(true);
        options.open(path)?.set_modified(modified)?;
    }
    #[cfg(unix)]
    if attrs && let Some(mode) = info.permissions {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o777))?;
    }
    #[cfg(windows)]
    if attrs && let Some(flags) = info.attributes {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
            FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM, SetFileAttributesW,
        };
        let flags = flags
            & (FILE_ATTRIBUTE_ARCHIVE
                | FILE_ATTRIBUTE_HIDDEN
                | FILE_ATTRIBUTE_SYSTEM
                | FILE_ATTRIBUTE_READONLY);
        let flags = if flags == 0 {
            FILE_ATTRIBUTE_NORMAL
        } else {
            flags
        };
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the UTF-16 path is NUL-terminated and lives through the call.
        if unsafe { SetFileAttributesW(wide.as_ptr(), flags) } == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn recycle(path: &Path) -> io::Result<()> {
    use std::{
        os::windows::ffi::OsStrExt,
        path::{Component, Prefix},
    };
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            UI::Shell::{
                FOF_NOERRORUI, FOF_SILENT, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation,
                IFileOperation, IFileOperationProgressSink, IShellItem,
                SHCreateItemFromParsingName, SHQUERYRBINFO, SHQueryRecycleBinW,
            },
        },
        core::PCWSTR,
    };
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(io::ErrorKind::Unsupported.into());
    };
    let drive = match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) if path.is_absolute() => letter,
        _ => return Err(io::ErrorKind::Unsupported.into()),
    };
    let root = [u16::from(drive), 58, 92, 0];
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: root and wide are terminated, the output struct carries its exact size.
    // COM is initialized on the dedicated worker and released after all interfaces.
    unsafe {
        if windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) != 3 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let mut info = SHQUERYRBINFO {
            cbSize: size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        SHQueryRecycleBinW(PCWSTR(root.as_ptr()), &mut info).map_err(io::Error::other)?;
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(io::Error::other)?;
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                // SAFETY: this guard only exists after a successful CoInitializeEx on this thread.
                unsafe { CoUninitialize() };
            }
        }
        let _apartment = Apartment;
        let item: IShellItem =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).map_err(io::Error::other)?;
        let operation: IFileOperation =
            CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)
                .map_err(io::Error::other)?;
        operation
            .SetOperationFlags(
                FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE | FOF_NOERRORUI | FOF_SILENT,
            )
            .map_err(io::Error::other)?;
        let guard: IFileOperationProgressSink = super::recycle_guard::RecycleOnly.into();
        operation
            .DeleteItem(&item, &guard)
            .map_err(io::Error::other)?;
        operation.PerformOperations().map_err(io::Error::other)?;
        if operation
            .GetAnyOperationsAborted()
            .map_err(io::Error::other)?
            .as_bool()
            || path.try_exists()?
        {
            return Err(io::ErrorKind::Unsupported.into());
        }
    }
    Ok(())
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn recycle(path: &Path) -> io::Result<()> {
    use crate::{FileSource, LocalFiles};
    use std::{env, os::unix::fs::DirBuilderExt, path::PathBuf};
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(io::ErrorKind::Unsupported)?;
    #[cfg(target_os = "macos")]
    let files = home.join(".Trash");
    #[cfg(target_os = "linux")]
    let root = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"))
        .join("Trash");
    #[cfg(target_os = "linux")]
    let files = root.join("files");
    let ensure = |dir: &Path| -> io::Result<()> {
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(dir)?;
        if !fs::symlink_metadata(dir)?.is_dir() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(())
    };
    #[cfg(target_os = "linux")]
    {
        ensure(&root)?;
        ensure(&root.join("info"))?;
    }
    ensure(&files)?;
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
        #[cfg(target_os = "linux")]
        let info = {
            use std::{
                io::Write,
                os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
            };
            name.push(".trashinfo");
            let info = root.join("info").join(name);
            let mut file = match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&info)
            {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            };
            let mut encoded = String::new();
            for &byte in source.as_os_str().as_bytes() {
                if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
                    encoded.push(char::from(byte));
                } else {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
            }
            let date = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
            if let Err(e) = writeln!(file, "[Trash Info]\nPath={encoded}\nDeletionDate={date}")
                .and_then(|_| file.sync_all())
            {
                let _ = fs::remove_file(&info);
                return Err(e);
            }
            info
        };
        // A cross-device rename fails without changing the source. Never fall back to unlink.
        match LocalFiles.rename_new(path, &target) {
            Ok(()) => return Ok(()),
            Err(error) => {
                #[cfg(target_os = "linux")]
                let _ = fs::remove_file(info);
                if error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(error);
                }
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
