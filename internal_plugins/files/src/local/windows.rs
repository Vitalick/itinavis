use super::*;

impl NativeFileSystem for NativeFiles {
    fn same_path(a: &Path, b: &Path) -> bool {
        a == b || a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
    }

    fn validate_name(name: &OsStr) -> io::Result<()> {
        let s = name.to_string_lossy();
        let base = s
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        let device = base
            .strip_prefix("COM")
            .or_else(|| base.strip_prefix("LPT"))
            .is_some_and(|n| {
                matches!(
                    n,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            });
        if s.contains([':', '*', '?', '"', '<', '>', '|'])
            || s.ends_with(['.', ' '])
            || s.chars().any(char::is_control)
            || device
            || matches!(
                base.as_str(),
                "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
            )
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(())
    }

    fn is_drive_path(path: &Path) -> bool {
        use std::path::{Component, Prefix};
        path.is_absolute()
            && matches!(path.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }

    fn is_link(meta: &fs::Metadata) -> bool {
        use std::os::windows::fs::MetadataExt;
        // Directory junctions and other reparse points can also create cycles.
        meta.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
    }

    fn scanned(path: PathBuf, kind: Kind, size: u64) -> Entry {
        let metadata = fs::symlink_metadata(&path).ok();
        Self::entry(path, kind, Some(size), metadata.as_ref())
    }

    fn entry(path: PathBuf, kind: Kind, size: Option<u64>, meta: Option<&fs::Metadata>) -> Entry {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
        };
        let attrs = meta.map_or(0, |m| m.file_attributes());
        Entry {
            path,
            kind,
            size,
            hidden: attrs & FILE_ATTRIBUTE_HIDDEN != 0,
            system: attrs & FILE_ATTRIBUTE_SYSTEM != 0,
            metadata: EntryMetadata {
                attributes: meta.map(|_| attrs),
                ..EntryMetadata::default()
            },
        }
    }

    fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

        // Get an extended-length path without following the entry or normalizing its name.
        let wide = |path: &Path| -> io::Result<Vec<u16>> {
            let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let folder = fs::canonicalize(parent.join("."))?;
            let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
            let path = crate::child_path(&folder, name)?;
            Ok(path.as_os_str().encode_wide().chain([0]).collect())
        };

        let from = wide(from)?;
        let to = wide(to)?;
        // SAFETY: both UTF-16 buffers are NUL-terminated and live throughout the call.
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn identity(path: &Path) -> io::Result<u128> {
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

    fn stage_id(handle: &fs::File) -> io::Result<u128> {
        handle_id(handle, true)
    }

    fn private_stage(options: &mut fs::OpenOptions) {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(0);
    }

    fn open_for_timestamp(path: &Path) -> io::Result<fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
        };
        fs::OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    }

    fn set_attributes(path: &Path, info: &EntryMetadata) -> io::Result<()> {
        if let Some(flags) = info.attributes {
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
}

fn handle_id(handle: &fs::File, require_private_stage: bool) -> io::Result<u128> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the live file handle and an initialized output buffer are valid during this call.
    if unsafe { GetFileInformationByHandle(handle.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if require_private_stage
        && (info.nNumberOfLinks != 1 || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((u128::from(info.dwVolumeSerialNumber) << 64)
        | (u128::from(info.nFileIndexHigh) << 32)
        | u128::from(info.nFileIndexLow))
}
