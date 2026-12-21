//! One monitor shared by local panes. Dropping the last pane stops polling.
use super::*;

struct Shared(WeakEntity<Catalog>);
impl Global for Shared {}

#[cfg(feature = "test-support")]
impl FilePane {
    /// Install a fixed catalog before creating any local panes. Keep the handle
    /// alive until the panes take ownership. No system or shell discovery runs.
    #[doc(hidden)]
    #[must_use]
    pub fn sample_places(
        drives: Vec<Drive>,
        places: Vec<(&'static str, PathBuf)>,
        pinned: Vec<PathBuf>,
        cx: &mut App,
    ) -> AnyEntity {
        let catalog = cx.new(|_| Catalog {
            drives,
            places,
            pinned,
            extras: HashMap::new(),
            discovery: None,
            probing: HashMap::new(),
            _timer: Task::ready(()),
        });
        cx.set_global(Shared(catalog.downgrade()));
        catalog.into_any()
    }
}

// Drive letters start out as local on Windows. The probe can refine the
// kind, but a different Unix device at the same path is a new mount.
pub(super) fn same_mount(a: &Drive, b: &Drive) -> bool {
    a.root == b.root && a.device == b.device
}

#[cfg(target_os = "macos")]
fn volume_name(root: &Path) -> Option<String> {
    use objc2::rc::autoreleasepool;
    use objc2_foundation::{NSString, NSURL, NSURLVolumeLocalizedNameKey};

    autoreleasepool(|_| {
        let url = NSURL::from_directory_path(root)?;
        let mut value = None;
        // SAFETY: Foundation writes an optional object for this read-only
        // resource key. Check that it is an NSString before reading it.
        unsafe {
            url.getResourceValue_forKey_error(&mut value, NSURLVolumeLocalizedNameKey)
                .ok()?;
        }
        Some(value?.downcast::<NSString>().ok()?.to_string())
    })
}

pub(super) struct Catalog {
    pub drives: Vec<Drive>,
    pub places: Vec<(&'static str, PathBuf)>,
    pub pinned: Vec<PathBuf>,
    pub extras: HashMap<PathBuf, super::computer::Volume>,
    discovery: Option<Task<()>>,
    probing: HashMap<PathBuf, Task<()>>,
    _timer: Task<()>,
}

impl Catalog {
    // GetLogicalDrives includes network mappings with drive letters only.
    // Keep shares reached by a UNC path available for this local session too.
    #[cfg(windows)]
    pub fn add_share(&mut self, root: &Path, cx: &mut Context<Self>) {
        if !self.drives.iter().any(|d| d.root == root) {
            let mut drives = self.drives.clone();
            drives.push(Drive::new(root, DriveKind::Network));
            self.merge(drives, false, cx);
        }
    }

    pub fn shared(cx: &mut App) -> Entity<Self> {
        if let Some(catalog) = cx
            .try_global::<Shared>()
            .and_then(|shared| shared.0.upgrade())
        {
            return catalog;
        }
        let catalog = cx.new(|cx: &mut Context<Self>| {
            let places = cx.background_spawn(async { super::computer::system_places() });
            cx.spawn(async move |owner, cx| {
                let places = places.await;
                let _ = owner.update(cx, |catalog, cx| {
                    catalog.places = places;
                    cx.notify();
                });
                #[cfg(windows)]
                {
                    let mut pinned = cx.background_spawn(async { super::pinned::load() }).await;
                    let _ = owner.update(cx, |catalog, cx| {
                        pinned.retain(|p| !catalog.places.iter().any(|(_, system)| system == p));
                        catalog.pinned = pinned;
                        cx.notify();
                    });
                }
            })
            .detach();
            cx.on_release(|catalog, cx| {
                for (_, volume) in catalog.extras.drain() {
                    if let Some(icon) = volume.icon {
                        cx.drop_image(icon, None);
                    }
                }
            })
            .detach();
            let timer = cx.spawn(async move |owner, cx| {
                let mut tick = 0;
                loop {
                    if owner
                        .update(cx, |catalog, cx| catalog.refresh(tick == 0, cx))
                        .is_err()
                    {
                        return;
                    }
                    // Refresh capacity less often than plug/unplug events.
                    tick = (tick + 1) % 6;
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                }
            });
            Self {
                drives: Vec::new(),
                places: Vec::new(),
                pinned: Vec::new(),
                extras: HashMap::new(),
                discovery: None,
                probing: HashMap::new(),
                _timer: timer,
            }
        });
        cx.set_global(Shared(catalog.downgrade()));
        catalog
    }

    pub fn refresh(&mut self, probe_all: bool, cx: &mut Context<Self>) {
        if self.discovery.is_some() {
            return;
        }
        let job = cx.background_spawn(async { itinavis_files::drives::list() });
        self.discovery = Some(cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |catalog, cx| {
                catalog.discovery = None;
                if let Ok(drives) = result {
                    #[cfg(windows)]
                    let drives = {
                        let mut drives = drives;
                        drives.extend(
                            catalog
                                .drives
                                .iter()
                                .filter(|d| super::is_share(&d.root))
                                .cloned(),
                        );
                        drives
                    };
                    catalog.merge(drives, probe_all, cx);
                }
            });
        }));
    }

    fn merge(&mut self, mut drives: Vec<Drive>, probe_all: bool, cx: &mut Context<Self>) {
        let retained: HashMap<_, _> = self
            .drives
            .iter()
            .filter(|old| drives.iter().any(|drive| same_mount(old, drive)))
            .map(|old| (old.root.as_path(), old))
            .collect();
        self.probing
            .retain(|root, _| retained.contains_key(root.as_path()));
        self.extras.retain(|root, volume| {
            if retained.contains_key(root.as_path()) {
                true
            } else {
                if let Some(icon) = volume.icon.take() {
                    cx.drop_image(icon, None);
                }
                false
            }
        });
        for drive in &mut drives {
            let old = retained.get(drive.root.as_path()).copied();
            if (probe_all || old.is_none()) && !self.probing.contains_key(&drive.root) {
                let mut sample = drive.clone();
                let job = cx.background_spawn(async move {
                    sample.probe();
                    #[cfg(target_os = "macos")]
                    if mac_disk_id(sample.device.as_deref()).is_some()
                        && let Some(name) = volume_name(&sample.root)
                    {
                        sample.label = name;
                    }
                    let volume = super::computer::Volume::probe(&sample);
                    (sample, volume)
                });
                let task = cx.spawn(async move |owner, cx| {
                    let (result, volume) = job.await;
                    let _ = owner.update(cx, |catalog, cx| {
                        if let Some(slot) =
                            catalog.drives.iter_mut().find(|d| same_mount(d, &result))
                        {
                            catalog.probing.remove(&result.root);
                            let changed = catalog
                                .extras
                                .get(&result.root)
                                .is_none_or(|old| !old.matches(&volume));
                            if changed
                                && let Some(old) =
                                    catalog.extras.insert(result.root.clone(), volume)
                                && let Some(icon) = old.icon
                            {
                                cx.drop_image(icon, None);
                            }
                            if changed || *slot != result {
                                *slot = result;
                                cx.notify();
                            }
                        }
                    });
                });
                self.probing.insert(drive.root.clone(), task);
            }
            if let Some(old) = old {
                drive.clone_from(old);
            }
        }
        if self.drives != drives {
            self.drives = drives;
            cx.notify();
        }
    }
}

#[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
mod tests {
    use super::{Catalog, Drive, DriveKind, HashMap};
    use gpui_kit::{AppContext, Entity, Task, TestAppContext};

    #[cfg(target_os = "macos")]
    #[test]
    fn startup_volume_has_a_display_name_even_without_a_mount_basename() {
        assert!(super::volume_name(std::path::Path::new("/")).is_some_and(|name| !name.is_empty()));
    }

    fn pending(cx: &mut TestAppContext, drive: Drive) -> Entity<Catalog> {
        cx.new(|cx| Catalog {
            drives: vec![drive.clone()],
            places: Vec::new(),
            pinned: Vec::new(),
            extras: HashMap::new(),
            probing: HashMap::from([(
                drive.root,
                cx.spawn(async |_, _| std::future::pending().await),
            )]),
            discovery: None,
            _timer: Task::ready(()),
        })
    }

    #[gpui_kit::test]
    fn replacing_a_mounted_device_discards_old_metadata_and_pending_probe(cx: &mut TestAppContext) {
        let mut next = Drive::new(std::env::current_dir().unwrap(), DriveKind::Local);
        next.device = Some("/dev/sdb1".into());
        let mut old = next.clone();
        old.device = Some("/dev/sda1".into());
        old.label = "previous".into();
        old.space = Some(itinavis_files::drives::Space {
            available: 1,
            total: 2,
        });
        let catalog = pending(cx, old);
        catalog.update(cx, |catalog, cx| {
            catalog.extras.insert(next.root.clone(), Default::default());
            catalog.merge(vec![next.clone()], false, cx);
            assert_eq!(catalog.drives, [next]);
            assert!(catalog.extras.is_empty());
            assert_eq!(catalog.probing.len(), 1);
        });
        cx.run_until_parked();
        catalog.update(cx, |catalog, _| {
            assert!(catalog.probing.is_empty());
            assert!(catalog.extras.contains_key(&catalog.drives[0].root));
        });
    }

    #[gpui_kit::test]
    fn pending_network_drive_does_not_hold_back_local_capacity_or_ejection(
        cx: &mut TestAppContext,
    ) {
        let current = std::env::current_dir().unwrap();
        let disk = Drive::new(current.ancestors().last().unwrap(), DriveKind::Local);
        let network = Drive::new("/test/pending-share", DriveKind::Network);
        let catalog = pending(cx, network.clone());
        catalog.update(cx, |catalog, cx| {
            let listed = Drive::new(network.root.clone(), DriveKind::Local);
            catalog.merge(vec![listed, disk.clone()], true, cx);
            assert_eq!(catalog.drives.len(), 2);
            assert_eq!(catalog.drives[0], network);
            assert_eq!(catalog.probing.len(), 2);
        });
        cx.run_until_parked();
        catalog.update(cx, |catalog, cx| {
            assert!(catalog.probing.contains_key(&network.root));
            assert!(catalog.drives[1].space.is_some());
            catalog.merge(vec![disk], false, cx);
            assert_eq!(catalog.drives.len(), 1);
            assert!(catalog.probing.is_empty());
            assert!(catalog.drives[0].space.is_some());
        });
    }
}
