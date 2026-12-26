use super::*;
use std::{ffi::OsString, path::Path};

#[cfg(target_os = "linux")]
impl DriveDiscovery for NativeDrives {
    fn list() -> io::Result<Vec<Drive>> {
        use std::{collections::BTreeMap, fs};
        let mut mounts = BTreeMap::new();
        for line in fs::read("/proc/self/mountinfo")?.split(|&c| c == b'\n') {
            if let Some(drive) = mount(line) {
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

    fn probe(drive: &mut Drive) {
        probe_mount(drive);
    }
}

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

fn mount(line: &[u8]) -> Option<Drive> {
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
        ["removable", "../removable"]
            .iter()
            .any(|name| std::fs::read(block.join(name)).is_ok_and(|value| value.starts_with(b"1")))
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
        mount(br"2 1 0:44 / /mnt/Project\040Files rw shared:2 - cifs //server/share rw").unwrap();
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
