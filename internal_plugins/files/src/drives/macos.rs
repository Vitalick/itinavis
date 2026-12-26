use super::*;

impl DriveDiscovery for NativeDrives {
    fn list() -> io::Result<Vec<Drive>> {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::Path};
        fn mount_path(field: &[libc::c_char]) -> PathBuf {
            let bytes = field
                .iter()
                .copied()
                .take_while(|&v| v != 0)
                .map(|v| v as u8)
                .collect();
            OsString::from_vec(bytes).into()
        }
        // SAFETY: a null buffer requests only the number of cached mount records.
        let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
        if count < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut records = Vec::<libc::statfs>::with_capacity(count as usize + 1);
        let bytes = (records.capacity() * size_of::<libc::statfs>())
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidData)?;
        // SAFETY: the OS writes at most the supplied capacity in bytes. Use only
        // the initialized records, even if a mount was added between calls.
        unsafe {
            let n = libc::getfsstat(records.as_mut_ptr(), bytes, libc::MNT_NOWAIT);
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            records.set_len((n as usize).min(records.capacity()));
        }
        let mut drives = Vec::new();
        for record in records {
            let root = mount_path(&record.f_mntonname);
            if root != Path::new("/")
                && (record.f_flags as i32 & libc::MNT_DONTBROWSE != 0
                    || root.starts_with("/System")
                    || root.starts_with("/dev"))
            {
                continue;
            }
            let kind = if record.f_flags as i32 & libc::MNT_LOCAL == 0 {
                DriveKind::Network
            } else if root.starts_with("/Volumes") {
                DriveKind::Removable
            } else {
                DriveKind::Local
            };
            drives.push(Drive::mounted(
                root,
                kind,
                mount_path(&record.f_mntfromname),
            ));
        }
        drives.sort_by(|a, b| a.root.cmp(&b.root));
        Ok(drives)
    }

    fn probe(drive: &mut Drive) {
        probe_mount(drive);
    }
}
