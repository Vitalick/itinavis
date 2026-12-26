use super::*;

impl DriveDiscovery for NativeDrives {
    fn probe(drive: &mut Drive) {
        use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
        use windows_sys::Win32::{
            Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW},
            System::{
                Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode},
                WindowsProgramming::{DRIVE_CDROM, DRIVE_REMOTE, DRIVE_REMOVABLE},
            },
        };
        let mut path: Vec<u16> = drive.root.as_os_str().encode_wide().collect();
        if path.last() != Some(&u16::from(b'\\')) {
            path.push(u16::from(b'\\'));
        }
        path.push(0);
        let mut label = [0; 261];
        let mut space = Space {
            available: 0,
            total: 0,
        };
        let mut previous = 0;
        // SAFETY: path is terminated, output buffers have the stated sizes, and
        // all optional outputs are null. Suppress empty-drive prompts on this
        // worker thread only and restore its settings before returning it.
        let (kind, has_label, has_space) = unsafe {
            let changed = SetThreadErrorMode(SEM_FAILCRITICALERRORS, &mut previous);
            let kind = GetDriveTypeW(path.as_ptr());
            let has_label = GetVolumeInformationW(
                path.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                0,
            );
            let has_space = GetDiskFreeSpaceExW(
                path.as_ptr(),
                &mut space.available,
                &mut space.total,
                null_mut(),
            );
            if changed != 0 {
                SetThreadErrorMode(previous, null_mut());
            }
            (kind, has_label, has_space)
        };
        drive.kind = match kind {
            DRIVE_REMOVABLE => DriveKind::Removable,
            DRIVE_CDROM => DriveKind::Optical,
            DRIVE_REMOTE => DriveKind::Network,
            _ => drive.kind,
        };
        if has_label != 0 {
            drive.label =
                String::from_utf16_lossy(label.split(|&v| v == 0).next().unwrap_or_default());
        }
        drive.space = (has_space != 0).then_some(space);
    }

    fn list() -> io::Result<Vec<Drive>> {
        // SAFETY: GetLogicalDrives takes no pointers, and only returns a bit mask.
        let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
        if mask == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((b'A'..=b'Z')
            .filter(|letter| mask & (1 << (letter - b'A')) != 0)
            .map(|letter| Drive::new(format!("{}:\\", char::from(letter)), DriveKind::Local))
            .collect())
    }
}
