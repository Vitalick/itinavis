//! Local mount discovery deliberately does not open the volumes. Probe each one
//! separately so a stale network mapping cannot hide the other drives.
use std::{io, path::PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DriveKind {
    Local,
    Removable,
    Network,
    Optical,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Space {
    pub available: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Drive {
    pub root: PathBuf,
    /// Local device behind a Unix mount. The mount point is still the navigation target.
    pub device: Option<PathBuf>,
    pub kind: DriveKind,
    pub label: String,
    pub space: Option<Space>,
}

impl Drive {
    pub fn new(root: impl Into<PathBuf>, kind: DriveKind) -> Self {
        Self {
            root: root.into(),
            device: None,
            kind,
            label: String::new(),
            space: None,
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    fn mounted(root: PathBuf, kind: DriveKind, source: PathBuf) -> Self {
        let mut drive = Self::new(root, kind);
        if kind != DriveKind::Network && source.starts_with("/dev") && source.file_name().is_some()
        {
            drive.device = Some(source);
        }
        drive
    }

    /// May block on the device. Missing capacity is distinct from a full disk.
    #[cfg(windows)]
    pub fn probe(&mut self) {
        use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
        use windows_sys::Win32::{
            Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW},
            System::{
                Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode},
                WindowsProgramming::{DRIVE_CDROM, DRIVE_REMOTE, DRIVE_REMOVABLE},
            },
        };
        let mut path: Vec<u16> = self.root.as_os_str().encode_wide().collect();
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
        self.kind = match kind {
            DRIVE_REMOVABLE => DriveKind::Removable,
            DRIVE_CDROM => DriveKind::Optical,
            DRIVE_REMOTE => DriveKind::Network,
            _ => self.kind,
        };
        if has_label != 0 {
            self.label =
                String::from_utf16_lossy(label.split(|&v| v == 0).next().unwrap_or_default());
        }
        self.space = (has_space != 0).then_some(space);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn probe(&mut self) {
        self.space = rustix::fs::statvfs(&self.root).ok().map(|stat| Space {
            available: stat.f_bavail.saturating_mul(stat.f_frsize),
            total: stat.f_blocks.saturating_mul(stat.f_frsize),
        });
    }

    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    pub fn probe(&mut self) {}
}

#[cfg(windows)]
pub fn list() -> io::Result<Vec<Drive>> {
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

#[cfg(target_os = "linux")]
pub fn list() -> io::Result<Vec<Drive>> {
    use std::{collections::BTreeMap, fs};
    let mut mounts = BTreeMap::new();
    for line in fs::read("/proc/self/mountinfo")?.split(|&c| c == b'\n') {
        if let Some(drive) = linux::mount(line) {
            mounts.insert(drive.root.clone(), drive);
        }
    }
    if let Ok(labels) = fs::read_dir("/dev/disk/by-label") {
        for entry in labels.flatten() {
            if let Ok(path) = fs::canonicalize(entry.path()) {
                for drive in mounts.values_mut() {
                    if drive.device.as_ref() == Some(&path) {
                        drive.label = entry.file_name().to_string_lossy().replace(r"\x20", " ");
                    }
                }
            }
        }
    }
    Ok(mounts.into_values().collect())
}

// Parse mountinfo on every test target, including Windows CI.
#[cfg(any(target_os = "linux", test))]
mod linux {
    use super::*;
    use std::{ffi::OsString, path::Path};

    fn path(raw: &[u8]) -> PathBuf {
        let mut bytes = Vec::with_capacity(raw.len());
        let mut rest = raw;
        while let Some((&ch, next)) = rest.split_first() {
            rest = next;
            if ch == b'\\'
                && let [a @ b'0'..=b'3', b @ b'0'..=b'7', c @ b'0'..=b'7', tail @ ..] = rest
            {
                bytes.push(((a - b'0') << 6) | ((b - b'0') << 3) | (c - b'0'));
                rest = tail;
            } else {
                bytes.push(ch);
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(bytes).into()
        }
        #[cfg(not(unix))]
        OsString::from(String::from_utf8_lossy(&bytes).into_owned()).into()
    }

    pub(super) fn mount(line: &[u8]) -> Option<Drive> {
        let mut fields = line.split(|&c| c == b' ');
        let dev = std::str::from_utf8(fields.nth(2)?).ok()?;
        let mount_root = fields.next()?;
        let root = path(fields.next()?);
        fields.find(|f| *f == b"-")?;
        let fs = fields.next()?;
        let source = path(fields.next()?);
        let network = matches!(
            fs,
            b"nfs" | b"nfs4" | b"cifs" | b"smb3" | b"9p" | b"fuse.sshfs" | b"davfs"
        );
        if root != Path::new("/")
            && (root.starts_with("/sys")
                || root.starts_with("/proc")
                || root.starts_with("/dev")
                || fs == b"squashfs"
                || !(network
                    || source.starts_with("/dev")
                    || matches!(fs, b"zfs" | b"fuseblk")
                    || root.starts_with("/media")
                    || root.starts_with("/run/media")
                    || root.starts_with("/mnt")))
        {
            return None;
        }
        // A bind mount can expose a single file (e.g. /etc/hosts in Docker).
        // Only check local subpaths. Do not probe a network share or hide a
        // volume just because its metadata is unavailable.
        if !network && mount_root != b"/" && source.starts_with("/dev") && root.is_file() {
            return None;
        }
        let kind = if network {
            DriveKind::Network
        } else if fs == b"iso9660" {
            DriveKind::Optical
        } else if root.starts_with("/media") || root.starts_with("/run/media") || removable(dev) {
            DriveKind::Removable
        } else {
            DriveKind::Local
        };
        Some(Drive::mounted(root, kind, source))
    }

    fn removable(dev: &str) -> bool {
        #[cfg(target_os = "linux")]
        {
            let block = Path::new("/sys/dev/block").join(dev);
            ["removable", "../removable"].iter().any(|name| {
                std::fs::read(block.join(name)).is_ok_and(|value| value.starts_with(b"1"))
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = dev;
            false
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn file_bind_mounts_are_not_drives() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hosts");
        std::fs::write(&file, "localhost").unwrap();
        let bind = |path: &Path| {
            let path = path.to_string_lossy().replace(' ', r"\040");
            let line = format!("7 1 8:64 /data/item {path} rw - ext4 /dev/sde rw");
            mount(line.as_bytes())
        };
        assert!(bind(&file).is_none());
        assert_eq!(bind(dir.path()).unwrap().root, dir.path());
    }

    #[test]
    fn distinguishes_mounts_with_escaped_names_from_system_entries() {
        let drive =
            mount(br"2 1 0:44 / /mnt/Project\040Files rw shared:2 - cifs //server/share rw")
                .unwrap();
        assert_eq!(drive.root, Path::new("/mnt/Project Files"));
        assert_eq!(drive.kind, DriveKind::Network);
        assert!(drive.device.is_none());
        let usb = mount(b"3 1 8:16 / /run/media/user/USB rw - vfat /dev/sdb1 rw").unwrap();
        assert_eq!(usb.kind, DriveKind::Removable);
        assert_eq!(usb.device.as_deref(), Some(Path::new("/dev/sdb1")));
        assert_eq!(usb.root, Path::new("/run/media/user/USB"));
        let system = mount(b"1 0 0:1 / / rw - ext4 /dev/nvme0n1p2 rw").unwrap();
        assert_eq!(system.device.as_deref(), Some(Path::new("/dev/nvme0n1p2")));
        assert!(
            mount(b"1 0 0:1 / / rw - overlay overlay rw")
                .unwrap()
                .device
                .is_none()
        );
        assert!(mount(b"4 1 0:45 / /proc rw - proc proc rw").is_none());
        assert!(mount(b"bad line").is_none());
    }
}

#[cfg(target_os = "macos")]
pub fn list() -> io::Result<Vec<Drive>> {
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

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn list() -> io::Result<Vec<Drive>> {
    Ok(vec![Drive::new("/", DriveKind::Local)])
}

#[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
#[test]
fn discovery_and_probe_are_separate_and_current_disk_has_capacity() {
    let current = std::env::current_dir().unwrap();
    let mut drive = list()
        .unwrap()
        .into_iter()
        .filter(|d| current.starts_with(&d.root))
        .max_by_key(|d| d.root.components().count())
        .unwrap();
    assert!(drive.space.is_none());
    drive.probe();
    let space = drive.space.unwrap();
    assert!(space.total > 0 && space.available <= space.total);
}
