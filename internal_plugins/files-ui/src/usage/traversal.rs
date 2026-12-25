//! Quick walks count bytes. A detailed walk can also serve quick requests.
//! The last consumer dropping its lease cancels immediately, even before GPUI
//! flushes the entity-release queue. A scan invalidated by a refresh is never
//! borrowed by requests made after the refresh.
use super::*;
use itinavis_files::FileSource;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{OnceLock, Weak},
};

type Tree = (Arc<Report>, Arc<preview::Counts>);

pub(super) enum ScanInput {
    Cached(Snapshots),
    Folders(Arc<Report>, usize, HashSet<usize>),
}

/// Tabs sharing snapshots may also join their unfinished walks. Keep only weak
/// references, so neither the registry nor a completed report holds a session.
#[derive(Clone, Default)]
pub(super) struct Traversals(Rc<RefCell<Vec<WeakEntity<Traversal>>>>);

impl Traversals {
    pub(super) fn contains(&self, run: &Entity<Traversal>) -> bool {
        self.0.borrow().contains(&run.downgrade())
    }

    pub(super) fn invalidate(&self, path: &Path, cx: &App) {
        self.0.borrow_mut().retain(|job| {
            job.upgrade()
                .is_some_and(|job| !job.read(cx).overlaps(path))
        });
    }
}

struct Lease(Scan);

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

pub(super) struct Traversal {
    source: Weak<dyn FileSource>,
    pub path: PathBuf,
    details: Arc<OnceLock<bool>>,
    pub result: Option<Result<Tree, String>>,
    lease: std::rc::Weak<Lease>,
    _ticker: Task<()>,
}

pub(crate) struct Pending {
    pub(super) scan: Scan,
    pub(super) run: Entity<Traversal>,
    _lease: Rc<Lease>,
    _watch: Subscription,
}

impl Pending {
    pub(super) fn watch<T: 'static>(
        location: Location,
        input: ScanInput,
        runs: Traversals,
        details: bool,
        cx: &mut Context<T>,
        observe: impl Fn(&mut T, Entity<Traversal>, &mut Context<T>) + 'static,
    ) -> Self {
        let (run, lease) = Traversal::acquire(location, input, runs, details, cx);
        Self {
            scan: lease.0.clone(),
            _lease: lease,
            _watch: cx.observe(&run, observe),
            run,
        }
    }
}

impl Traversal {
    // A map can upgrade a queued measurement until its worker commits to
    // counting alone. Once started, a summary cannot provide any branches.
    pub(super) fn request_tree(&self) -> bool {
        *self.details.get_or_init(|| true)
    }

    fn overlaps(&self, path: &Path) -> bool {
        self.path.starts_with(path) || path.starts_with(&self.path)
    }

    fn acquire(
        location: Location,
        input: ScanInput,
        runs: Traversals,
        details: bool,
        cx: &mut App,
    ) -> (Entity<Self>, Rc<Lease>) {
        let source = Arc::downgrade(&location.source);
        if let Some(active) = runs
            .0
            .borrow()
            .iter()
            .filter_map(WeakEntity::upgrade)
            .find_map(|entity| {
                let run = entity.read(cx);
                if run.result.is_none()
                    && run.overlaps(&location.path)
                    && run.source.ptr_eq(&source)
                {
                    let lease = run.lease.upgrade()?;
                    if details {
                        if !run.request_tree() {
                            return None;
                        }
                    } else if run.path != location.path && run.details.get() != Some(&true) {
                        return None;
                    }
                    return Some((entity, lease));
                }
                None
            })
        {
            return active;
        }
        let threads = itinavis_plugins::settings()
            .ok()
            .and_then(|settings| {
                settings
                    .get("analysis")?
                    .get("threads")?
                    .as_str()?
                    .parse()
                    .ok()
            })
            .unwrap_or(4);
        let lease = Rc::new(Lease(Scan::with_threads(threads)));
        let task = cx.new(|cx| {
            let path = location.path.clone();
            let worker = lease.0.clone();
            let details = Arc::new(if details {
                OnceLock::from(true)
            } else {
                OnceLock::new()
            });
            let mode = details.clone();
            let job = cx.background_spawn(async move {
                let detailed = *mode.get_or_init(|| false);
                match input {
                    ScanInput::Cached(snapshots) => snapshots.scan(&location, &worker, detailed),
                    ScanInput::Folders(report, root, ids) => {
                        report.rescan_folders(&location, root, &ids, &worker)
                    }
                }
                .map(|report| {
                    let counts = if detailed {
                        preview::counts(&report)
                    } else {
                        Default::default()
                    };
                    (Arc::new(report), Arc::new(counts))
                })
            });
            cx.spawn(async move |entity, cx| {
                let result = job.await.map_err(|e| e.to_string());
                let _ = entity.update(cx, |run: &mut Self, cx| {
                    run.result = Some(result);
                    cx.notify();
                });
            })
            .detach();
            let ticker = cx.spawn(async move |entity, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    if entity.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            });
            Self {
                source,
                path,
                details,
                lease: Rc::downgrade(&lease),
                result: None,
                _ticker: ticker,
            }
        });
        let mut runs = runs.0.borrow_mut();
        runs.retain(|job| job.upgrade().is_some());
        runs.push(task.downgrade());
        (task, lease)
    }
}
