//! A detached map owns its cursor and zoom stack. Changing its selection must
//! never move the cursor, change directories or trigger reads in the file tab.
use super::*;
use crate::activity::Status;
use itinavis_files::FileSource;
use std::{sync::Weak, time::Instant};
use traversal::ScanInput;

mod list;
mod rescan;
mod view;

type Tree = (Arc<Report>, Arc<preview::Counts>);

enum Plan {
    Cached(Tree, usize),
    Start(Location, ScanInput, traversal::Traversals),
}

pub(crate) struct SpaceAnalysis {
    pub(crate) host: Option<WeakEntity<FilePane>>,
    pub(crate) pane: WeakEntity<FilePane>,
    source: Weak<dyn FileSource>,
    path: PathBuf,
    title: SharedString,
    remote: bool,
    exact: bool,
    _release: Option<Subscription>,
    focus: FocusHandle,
    cursor_menu: FocusHandle,
    pub(crate) expanded: bool,
    in_tab: bool,
    pending: Option<Pending>,
    started: Instant,
    elapsed: Duration,
    progress: itinavis_analysis::Progress,
    map: Option<SizeMap>,
    counts: Arc<preview::Counts>,
    error: Option<String>,
    selected: Option<Target>,
    marked_folders: HashSet<usize>,
    row: usize,
    order: Vec<usize>,
    hovered_row: Option<usize>,
    scroll: UniformListScrollHandle,
    split: Entity<gpui_kit::component::resizable::ResizableState>,
}

impl Focusable for SpaceAnalysis {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SpaceAnalysis {
    /// Dropping the window-bound resolver cancels navigation, not the scan.
    pub(crate) fn cancel_reveal(&mut self, cx: &mut Context<Self>) {
        if self
            .map
            .as_mut()
            .and_then(|map| map.opening.take())
            .is_some()
        {
            cx.notify();
        }
    }

    pub(crate) fn new(
        pane: &FilePane,
        owner: WeakEntity<FilePane>,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = if selected && pane.on_folder() {
            pane.current().unwrap().path.clone()
        } else {
            pane.folder.path.clone()
        };
        let release = owner.upgrade().map(|entity| {
            cx.observe_release(&entity, |view, _, cx| {
                view.pending = None;
                if let Some(map) = &mut view.map {
                    map.opening = None;
                }
                view.error = Some(label("usage.analysis.source_closed"));
                cx.notify();
            })
        });
        let mut view = Self {
            host: None,
            title: pane.path_label(&path),
            path,
            pane: owner,
            source: Arc::downgrade(&pane.folder.source),
            remote: pane.folder.source.is_remote(),
            exact: pane.options.exact_bytes,
            _release: release,
            focus: cx.focus_handle(),
            cursor_menu: cx.focus_handle(),
            expanded: false,
            in_tab: pane.activities.in_tabs(),
            pending: None,
            started: Instant::now(),
            elapsed: Duration::ZERO,
            progress: Default::default(),
            map: None,
            counts: Arc::default(),
            error: None,
            selected: None,
            marked_folders: HashSet::new(),
            row: 0,
            order: Vec::new(),
            hovered_row: None,
            scroll: UniformListScrollHandle::default(),
            split: cx.new(|_| Default::default()),
        };
        view.begin(view.plan(pane, false), cx);
        view
    }

    pub(crate) fn status(&self) -> Status {
        if self.pending.is_some() {
            Status::Running
        } else if self.map.is_some() {
            Status::Done
        } else if self.error.is_some() {
            Status::Failed
        } else {
            Status::Stopped
        }
    }

    fn progress(&self) -> itinavis_analysis::Progress {
        self.pending
            .as_ref()
            .map_or(self.progress, |p| p.scan.progress())
    }

    pub(crate) fn summary(&self) -> String {
        format!(
            "{} · {}",
            self.title,
            format_size(self.progress().bytes, self.exact)
        )
    }

    pub(crate) fn caption(&self) -> String {
        let name = self
            .path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy();
        format!("{} · {name}", label("usage.analysis.tab"))
    }

    fn same_source(&self, pane: &FilePane) -> bool {
        self.source.ptr_eq(&Arc::downgrade(&pane.folder.source))
    }

    fn plan(&self, pane: &FilePane, refresh: bool) -> Plan {
        let location = pane.folder.at(self.path.clone());
        if !refresh && let Some((report, root)) = pane.snapshots.get(&location) {
            let counts = pane.sizes.counts_for(&report).unwrap_or_default();
            return Plan::Cached((report, counts), root);
        }
        let snapshots = if refresh {
            Snapshots::default()
        } else {
            pane.snapshots.trees_only()
        };
        Plan::Start(
            location,
            ScanInput::Cached(snapshots),
            pane.sizes.runs.clone(),
        )
    }

    fn begin(&mut self, plan: Plan, cx: &mut Context<Self>) {
        let (location, input, runs) = match plan {
            Plan::Cached((report, counts), root) => {
                self.present(report, root, counts);
                return;
            }
            Plan::Start(location, input, runs) => (location, input, runs),
        };
        self.order.clear();
        self.hovered_row = None;
        self.pending = Some(Pending::watch(
            location,
            input,
            runs,
            true,
            cx,
            move |view, run, cx| {
                if view.pending.as_ref().is_none_or(|p| p.run != run) {
                    return;
                }
                let task = run.read(cx);
                let Some(result) = task.result.clone() else {
                    view.sort_live(cx);
                    cx.notify();
                    return;
                };
                let path = task.path.clone();
                view.pending = None;
                view.elapsed = view.started.elapsed();
                let next = view
                    .pane
                    .update(cx, |pane, cx| {
                        if !view.same_source(pane) {
                            return Err("usage.analysis.source_closed");
                        }
                        if !pane.sizes.runs.contains(&run) {
                            return Err("usage.map.changed");
                        }
                        if let Ok((report, counts)) = &result {
                            pane.accept_analysis(&path, report, counts, cx);
                        }
                        Ok((path != view.path).then(|| view.plan(pane, false)))
                    })
                    .unwrap_or(Err("usage.analysis.source_closed"));
                match next {
                    Ok(Some(plan)) => view.begin(plan, cx),
                    Ok(None) => {}
                    Err(key) => view.error = Some(label(key)),
                }
                // Retain a historical report after a refresh, without
                // publishing its stale sizes back to the live listing.
                if path == view.path {
                    match result {
                        Ok((report, counts)) => view.present(report, 0, counts),
                        Err(message) => view.error = Some(message),
                    }
                }
                cx.notify();
            },
        ));
    }

    fn present(&mut self, report: Arc<Report>, root: usize, counts: Arc<preview::Counts>) {
        let mut map = SizeMap::snapshot(report, root);
        let row = self.restore_position(&mut map);
        let node = &map.report.nodes[root];
        map.visible.clone_from(&node.children);
        self.progress = map.report.progress;
        if root != 0 {
            self.progress.bytes = node.bytes;
            let (files, folders) = counts.get(&root).copied().unwrap_or_default();
            self.progress.files = files as u64;
            self.progress.folders = folders as u64 + 1;
            if node.complete {
                self.progress.skipped = 0;
            }
        }
        self.counts = counts;
        self.map = Some(map);
        self.marked_folders.clear();
        self.select_row(row);
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if self.map.is_none() {
            self.progress = self.progress();
        }
        self.elapsed = self.started.elapsed();
        self.pending = None;
        cx.notify();
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        if let Some(owner) = self.pane.upgrade().filter(|e| self.same_source(e.read(cx))) {
            self.map = None;
            self.error = None;
            self.progress = Default::default();
            self.started = Instant::now();
            self.elapsed = Duration::ZERO;
            self.selected = None;
            self.marked_folders.clear();
            self.scroll = UniformListScrollHandle::default();
            self.counts = Arc::default();
            // A forced recount must not join an older in-flight walk. Its
            // existing consumers may finish, but cannot publish stale sizes.
            owner.update(cx, |pane, cx| {
                let changed = pane.folder.at(self.path.clone());
                pane.invalidate_sizes(&changed, cx);
            });
            self.begin(self.plan(owner.read(cx), true), cx);
        } else {
            self.error = Some(label("usage.analysis.source_closed"));
        }
        cx.notify();
    }
}

impl FilePane {
    pub(super) fn accept_analysis(
        &mut self,
        path: &Path,
        report: &Arc<Report>,
        counts: &Arc<preview::Counts>,
        cx: &mut Context<Self>,
    ) {
        let location = self.folder.at(path.to_owned());
        if report.nodes.is_empty()
            || self
                .snapshots
                .get(&location)
                .is_some_and(|(r, _)| Arc::ptr_eq(&r, report))
        {
            return;
        }
        self.snapshots.insert(location, report.clone());
        self.sizes.record_shared(report, counts.clone());
        self.sizes.errors.remove(path);
        if self.is_computer() {
            return;
        }
        if self.folder.path.starts_with(path) {
            if let Some((tree, root)) = self.snapshots.get(&self.folder) {
                let sizes: HashMap<_, _> = tree.nodes[root]
                    .children
                    .iter()
                    .map(|&id| &tree.nodes[id])
                    .filter(|node| node.kind == Kind::Folder)
                    .map(|node| (node.name.as_os_str(), node.bytes))
                    .collect();
                for entry in self
                    .entries
                    .iter_mut()
                    .chain(&mut self.hidden)
                    .filter(|e| e.kind == Kind::Folder)
                {
                    entry.size = entry
                        .path
                        .file_name()
                        .and_then(|name| sizes.get(name).copied());
                }
                self.partial = PartialScan::new(&self.folder.path, &tree, root);
            }
        } else if path.parent() == Some(self.folder.path.as_path()) {
            self.snapshots.fill_sizes(&self.folder, &mut self.entries);
            self.snapshots.fill_sizes(&self.folder, &mut self.hidden);
        } else {
            return;
        }
        self.sizes_changed(cx);
        cx.emit(PaneEvent::Selection);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{FilePane, PaneOptions, SpaceAnalysis, Status};
    use gpui_kit::{AppContext, TestAppContext};
    use itinavis_files::{LocalFiles, Location};
    use std::{fs, sync::Arc};

    #[gpui_kit::test]
    fn rescan_selected_keeps_zoom_and_cursor_when_the_size_order_changes(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let location = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        for (dir, data) in [("a/x", "a"), ("a/y", "bbb"), ("b", "c")] {
            fs::create_dir_all(temp.path().join(dir)).unwrap();
            fs::write(temp.path().join(dir).join("file"), data).unwrap();
        }
        let pane = cx.new(|cx| FilePane::new(location, PaneOptions::default(), cx));
        cx.run_until_parked();
        let view = pane.update(cx, |p, cx| {
            let owner = cx.weak_entity();
            cx.new(|cx| SpaceAnalysis::new(p, owner, false, cx))
        });
        cx.run_until_parked();
        fs::write(temp.path().join("b/file"), "cccc").unwrap();
        fs::write(temp.path().join("a/x/file"), "aaaaa").unwrap();
        view.update(cx, |v, cx| {
            let b = SpaceAnalysis::children(v.map.as_ref().unwrap())[1];
            v.toggle_folder(b, cx);
            v.zoom();
            v.select_row(1);
            let x = SpaceAnalysis::children(v.map.as_ref().unwrap())[1];
            v.toggle_folder(x, cx);
            v.rescan_selected(Some(x), cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let v = view.read(cx);
            assert_eq!(v.progress.bytes, 12);
            let map = v.map.as_ref().unwrap();
            assert_eq!(map.viewport().bytes, 8);
            assert_eq!(map.report.nodes[map.viewport().folder].name, "a");
            assert_eq!(v.counts[&map.root], (3, 4));
            assert_eq!(v.row, 0);
            assert_eq!(
                map.report.nodes[SpaceAnalysis::children(map)[v.row]].name,
                "x"
            );
            let p = pane.read(cx);
            assert_eq!(p.snapshots.get(&p.folder).unwrap().0.progress, v.progress);
        });
    }

    #[gpui_kit::test]
    fn forced_recount_does_not_borrow_a_previous_readers_walk(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("file");
        fs::write(&file, b"old").unwrap();
        let location = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        let pane = cx.new(|cx| FilePane::new(location, PaneOptions::default(), cx));
        cx.run_until_parked();
        let (one, two) = pane.update(cx, |p, cx| {
            let owner = cx.weak_entity();
            let one = cx.new(|cx| SpaceAnalysis::new(p, owner.clone(), false, cx));
            let two = cx.new(|cx| SpaceAnalysis::new(p, owner, false, cx));
            (one, two)
        });
        cx.update(|cx| {
            let run = two.read(cx).pending.as_ref().unwrap().run.clone();
            assert_eq!(one.read(cx).pending.as_ref().unwrap().run, run);
            one.update(cx, |view, cx| view.stop(cx));
            fs::write(&file, b"changed").unwrap();
            one.update(cx, |view, cx| view.restart(cx));
            assert_ne!(one.read(cx).pending.as_ref().unwrap().run, run);
            assert_eq!(two.read(cx).pending.as_ref().unwrap().run, run);
        });
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(one.read(cx).progress.bytes, 7));
    }

    #[gpui_kit::test]
    fn stopping_one_view_keeps_another_alive_and_restart_is_explicit(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("file");
        fs::write(&path, b"abc").unwrap();
        let location = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        let pane = cx.new(|cx| FilePane::new(location, PaneOptions::default(), cx));
        cx.run_until_parked();
        let (one, two) = pane.update(cx, |p, cx| {
            let owner = cx.weak_entity();
            let one = cx.new(|cx| SpaceAnalysis::new(p, owner.clone(), false, cx));
            let two = cx.new(|cx| SpaceAnalysis::new(p, owner, false, cx));
            one.update(cx, |view, cx| view.stop(cx));
            (one, two)
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(one.read(cx).status(), Status::Stopped);
            assert_eq!(two.read(cx).status(), Status::Done);
            assert_eq!(two.read(cx).progress.bytes, 3);
        });
        fs::write(&path, b"abcd").unwrap();
        one.update(cx, |view, cx| view.restart(cx));
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(one.read(cx).progress.bytes, 4);
            assert_eq!(two.read(cx).progress.bytes, 3);
        });
        drop(pane);
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(one.read(cx).pane.upgrade().is_none());
            assert_eq!(one.read(cx).status(), Status::Done);
        });
    }
}
