//! Space counts bytes. Only an explicit map request needs an indexed tree.
use super::*;

impl FilePane {
    pub(crate) fn current_folder_entry(&self) -> Entry {
        let size = self
            .snapshots
            .get(&self.folder)
            .map(|(report, root)| report.nodes[root].bytes)
            .or_else(|| {
                self.snapshots
                    .total(&self.folder)
                    .map(|report| report.progress.bytes)
            });
        Entry::posix(self.folder.path.clone(), Kind::Folder, size)
    }

    /// Seed a new tab before its first listing arrives. Reports remain shared and
    /// immutable. The new listing still checks its own entries against the snapshot.
    pub fn inherit_sizes(&mut self, original: &Self) {
        if self.history.is_empty() && Arc::ptr_eq(&self.folder.source, &original.folder.source) {
            self.snapshots = original.snapshots.clone();
            self.sizes.stats.clone_from(&original.sizes.stats);
            self.sizes.runs = original.sizes.runs.clone();
        }
    }

    pub(crate) fn restore_sizes(&mut self) {
        let cached = self.snapshots.get(&self.folder).is_some();
        self.snapshots.restore(&self.folder, &mut self.entries);
        if cached && self.snapshots.get(&self.folder).is_none() {
            // A fresh listing contradicted the old snapshot. A walk started
            // from that snapshot must not reinsert the discarded branch.
            self.sizes.runs = Default::default();
            self.scan = None;
        }
        self.partial = self
            .snapshots
            .get(&self.folder)
            .and_then(|(report, root)| PartialScan::new(&self.folder.path, &report, root));
    }

    pub fn measure(&mut self, cx: &mut Context<Self>) {
        self.interrupt_navigation(cx);
        if !self.can_mark_cursor() {
            return;
        }
        if !self.on_parent() && !self.on_folder() {
            self.mark(cx);
            return;
        }
        let Some(path) = self.cursor_path().map(Path::to_owned) else {
            return;
        };
        if self.options.folder_space == FolderSpace::Measure {
            if self.measurement_pending(&path) {
                self.stop_measurement(&path, cx);
            } else {
                self.request_measurement(path, false, cx);
            }
        } else {
            self.mark(cx);
            self.measure_marked_folders([path], cx);
        }
    }

    pub fn map_open(&self) -> bool {
        self.map.is_some() || self.scan.as_ref().is_some_and(|job| job.show_map)
    }

    pub fn toggle_map(&mut self, cx: &mut Context<Self>) {
        if self.map_open() {
            let nested = self.nested_map_selection();
            self.scan = None;
            self.map = None;
            if nested {
                cx.emit(PaneEvent::Selection);
            }
            self.next_measurement(cx);
            cx.notify();
        } else if self.ready() && crate::ActivityKind::Space.enabled() {
            if let Some(job) = &mut self.scan {
                job.pending.run.read(cx).request_tree();
                job.show_map = true;
                cx.notify();
            } else {
                self.start_scan(self.folder.clone(), true, cx);
            }
        }
    }

    pub(super) fn start_scan(
        &mut self,
        location: Location,
        show_map: bool,
        cx: &mut Context<Self>,
    ) {
        self.partial = None;
        self.report = None;
        if let Some((report, root)) = self.snapshots.get(&location) {
            self.partial = PartialScan::new(&location.path, &report, root);
            if show_map {
                self.map = Some(SizeMap::new(&self.entries, report, root, self.options));
            } else if let Some(entry) = self.entries.iter_mut().find(|e| e.path == location.path) {
                entry.size = Some(report.nodes[root].bytes);
                self.sizes_changed(cx);
            }
            cx.notify();
            return;
        }
        if !show_map && let Some(report) = self.snapshots.total(&location) {
            self.partial = PartialScan::new(&location.path, &report, 0);
            if let Some(entry) = self.entries.iter_mut().find(|e| e.path == location.path) {
                entry.size = Some(report.progress.bytes);
                self.sizes_changed(cx);
            }
            cx.notify();
            return;
        }
        self.map = None;
        let path = location.path.clone();
        let pending = Pending::watch(
            location,
            traversal::ScanInput::Cached(self.snapshots.trees_only()),
            self.sizes.runs.clone(),
            show_map,
            cx,
            |pane, run, cx| {
                if pane.scan.as_ref().is_none_or(|job| job.pending.run != run) {
                    return;
                }
                if !pane.sizes.runs.contains(&run) {
                    pane.scan = None;
                    pane.next_measurement(cx);
                    cx.notify();
                    return;
                }
                let task = run.read(cx);
                if let Some(result) = task.result.clone() {
                    let job = pane.scan.take().unwrap();
                    if task.path != job.path {
                        // This traversal covered a parent or child. Use the
                        // cached branch, walking only what wasn't covered.
                        let base = task.path.clone();
                        if let Ok((report, counts)) = result {
                            pane.accept_analysis(&base, &report, &counts, cx);
                        }
                        let location = if job.show_map {
                            pane.folder.clone()
                        } else {
                            pane.folder.at(job.path)
                        };
                        pane.start_scan(location, job.show_map, cx);
                    } else {
                        match result {
                            Ok((report, counts)) => pane.finish_scan(&job, report, counts, cx),
                            Err(e) => {
                                let error = format!("{} · {e}", label("status.failed"));
                                pane.sizes.errors.insert(job.path, error.clone());
                                pane.report = Some(error);
                            }
                        }
                    }
                    pane.next_measurement(cx);
                }
                if pane.on_folder() {
                    cx.emit(PaneEvent::Selection);
                }
                cx.notify();
            },
        );
        self.scan = Some(SizeJob {
            path,
            show_map,
            scan: pending.scan.clone(),
            started: std::time::Instant::now(),
            pending,
        });
        cx.notify();
    }

    fn finish_scan(
        &mut self,
        job: &SizeJob,
        report: Arc<Report>,
        counts: Arc<preview::Counts>,
        cx: &mut Context<Self>,
    ) {
        self.partial = PartialScan::new(&job.path, &report, 0);
        let location = self.folder.at(job.path.clone());
        if report.nodes.is_empty() && self.snapshots.get(&location).is_some() {
            // A detached map finished while we were still counting bytes.
            self.start_scan(
                if job.show_map {
                    self.folder.clone()
                } else {
                    location
                },
                job.show_map,
                cx,
            );
            return;
        }
        if self
            .snapshots
            .get(&location)
            .is_none_or(|(r, _)| !Arc::ptr_eq(&r, &report))
        {
            self.snapshots.insert(location, report.clone());
            if !report.nodes.is_empty() {
                self.sizes.record_shared(&report, counts);
            }
        }
        let mut rows = self.entries.iter_mut().chain(&mut self.hidden);
        if job.path == self.folder.path && !report.nodes.is_empty() {
            for entry in rows.filter(|e| e.kind == Kind::Folder) {
                entry.size = entry
                    .path
                    .file_name()
                    .and_then(|name| report.sizes.get(name).copied());
            }
        } else if let Some(entry) = rows.find(|e| e.path == job.path && e.kind == Kind::Folder) {
            entry.size = Some(report.progress.bytes);
        } else if self.folder.path != job.path && self.folder.path.starts_with(&job.path) {
            let cursor = self.current().map(|e| e.path.clone());
            self.entries.append(&mut self.hidden);
            self.restore_sizes();
            self.refilter(cursor, cx);
        }
        self.sizes_changed(cx);
        if !job.show_map
            && self.report.is_none()
            && let Some(method) = method_label(report.method)
            && let Some(reason) = scan_reason(report.notes)
        {
            let name = self.entry_name(&job.path, true);
            self.report = Some(format!("{method} · {reason} · {name}"));
        }
        if job.show_map && self.ready() {
            if job.path == self.folder.path && !report.nodes.is_empty() {
                self.map = Some(SizeMap::new(&self.entries, report, 0, self.options));
            } else {
                self.start_scan(self.folder.clone(), true, cx);
            }
        }
    }

    pub(super) fn sizes_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_marked();
        if self.size_sort() {
            self.reorder(cx);
        }
    }

    /// Forget snapshots affected by a refresh or a mutation in another pane.
    pub fn invalidate_sizes(&mut self, changed: &Location, cx: &mut Context<Self>) {
        if !Arc::ptr_eq(&self.folder.source, &changed.source) {
            return;
        }
        self.sizes.runs.invalidate(&changed.path, cx);
        let overlaps =
            |path: &Path| changed.path.starts_with(path) || path.starts_with(&changed.path);
        let cached = self.snapshots.get(&self.folder).is_some();
        let removed = self.snapshots.invalidate(changed);
        self.sizes.errors.retain(|p, _| !overlaps(p));
        self.sizes.queue.retain(|p| !overlaps(p));
        if self
            .scan
            .as_ref()
            .is_some_and(|job| overlaps(&job.path) || !self.sizes.runs.contains(&job.pending.run))
        {
            self.scan = None;
            cx.notify();
        }
        let lost_snapshot = removed && cached && self.snapshots.get(&self.folder).is_none();
        if !overlaps(&self.folder.path) && !lost_snapshot {
            return;
        }
        let nested = self.nested_map_selection();
        self.map = None;
        self.partial = None;
        for item in self
            .entries
            .iter_mut()
            .chain(&mut self.hidden)
            .filter(|e| e.kind == Kind::Folder)
        {
            item.size = None;
        }
        self.snapshots.fill_sizes(&self.folder, &mut self.entries);
        self.snapshots.fill_sizes(&self.folder, &mut self.hidden);
        self.next_measurement(cx);
        self.sizes_changed(cx);
        if nested {
            cx.emit(PaneEvent::Selection);
        }
        cx.notify();
    }
}
