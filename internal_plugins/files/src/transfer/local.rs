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
