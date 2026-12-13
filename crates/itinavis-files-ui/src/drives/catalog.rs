//! One monitor shared by local panes. Dropping the last pane stops polling.
use super::*;

struct Shared(WeakEntity<Catalog>);
impl Global for Shared {}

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
        // A removed device's late results must not populate a replacement at the same path.
        self.probing
            .retain(|root, _| drives.iter().any(|d| d.root == *root));
        self.extras.retain(|root, volume| {
            if drives.iter().any(|drive| drive.root == *root) {
                true
            } else {
                if let Some(icon) = volume.icon.take() {
                    cx.drop_image(icon, None);
                }
                false
            }
        });
        for drive in &mut drives {
            let old = self.drives.iter().find(|old| old.root == drive.root);
            if (probe_all || old.is_none()) && !self.probing.contains_key(&drive.root) {
                let mut sample = drive.clone();
                let job = cx.background_spawn(async move {
                    sample.probe();
                    let volume = super::computer::Volume::probe(&sample);
                    (sample, volume)
                });
                let task = cx.spawn(async move |owner, cx| {
                    let (result, volume) = job.await;
                    let _ = owner.update(cx, |catalog, cx| {
                        catalog.probing.remove(&result.root);
                        if let Some(slot) =
                            catalog.drives.iter_mut().find(|d| d.root == result.root)
                        {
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
    use gpui_kit::{AppContext, Task, TestAppContext};

    #[gpui_kit::test]
    fn pending_network_drive_does_not_hold_back_local_capacity_or_ejection(
        cx: &mut TestAppContext,
    ) {
        let current = std::env::current_dir().unwrap();
        let disk = Drive::new(current.ancestors().last().unwrap(), DriveKind::Local);
        let network = Drive::new("/test/pending-share", DriveKind::Network);
        let catalog = cx.new(|cx| Catalog {
            drives: vec![network.clone()],
            places: Vec::new(),
            pinned: Vec::new(),
            extras: HashMap::new(),
            probing: HashMap::from([(
                network.root.clone(),
                cx.spawn(async |_, _| std::future::pending().await),
            )]),
            discovery: None,
            _timer: Task::ready(()),
        });
        catalog.update(cx, |catalog, cx| {
            catalog.merge(vec![network.clone(), disk.clone()], true, cx);
            assert_eq!(catalog.drives.len(), 2);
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
