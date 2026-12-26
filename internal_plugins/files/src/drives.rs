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
    pub fn probe(&mut self) {
        NativeDrives::probe(self);
    }
}

pub fn list() -> io::Result<Vec<Drive>> {
    NativeDrives::list()
}

struct NativeDrives;

trait DriveDiscovery {
    fn list() -> io::Result<Vec<Drive>>;
    fn probe(drive: &mut Drive);
}

#[cfg(windows)]
mod windows;
// Parse mountinfo on every test target, including Windows CI.
#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn probe_mount(drive: &mut Drive) {
    drive.space = rustix::fs::statvfs(&drive.root).ok().map(|stat| Space {
        available: stat.f_bavail.saturating_mul(stat.f_frsize),
        total: stat.f_blocks.saturating_mul(stat.f_frsize),
    });
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
impl DriveDiscovery for NativeDrives {
    fn list() -> io::Result<Vec<Drive>> {
        Ok(vec![Drive::new("/", DriveKind::Local)])
    }
    fn probe(_drive: &mut Drive) {}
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
