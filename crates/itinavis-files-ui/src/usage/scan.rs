//! Space and the map share one cancellable scan and its immutable result.
use super::*;

impl FilePane {
    /// Seed a new tab before its first listing arrives. Reports remain shared and
    /// immutable. The new listing still checks its own entries against the snapshot.
    pub fn inherit_sizes(&mut self, original: &Self) {
        if self.history.is_empty() && Arc::ptr_eq(&self.folder.source, &original.folder.source) {
            self.snapshots = original.snapshots.clone();
            self.sizes.stats.clone_from(&original.sizes.stats);
        }
    }

    pub(crate) fn restore_sizes(&mut self) {
        self.snapshots.restore(&self.folder, &mut self.entries);
        self.partial = self
            .snapshots
            .get(&self.folder)
            .and_then(|(report, root)| PartialScan::new(&self.folder.path, &report, root));
    }

    pub fn measure(&mut self, cx: &mut Context<Self>) {
        if !self.ready() || self.on_parent() || self.nested_map_selection() {
            return;
        }
        if !self.on_folder() {
            self.mark(cx);
            return;
        }
        let Some(path) = self.current().map(|e| e.path.clone()) else {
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
            if self.options.folder_space == FolderSpace::MarkAndMeasure
                && (!self.folder.source.is_remote() || self.options.auto_measure_remote)
                && self.marked.contains(&path)
            {
                self.request_measurement(path, false, cx);
            }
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
        } else if self.ready() {
            if let Some(job) = &mut self.scan {
                // Finish the measurement first, even if the requested map is its parent.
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
        self.map = None;
        let scan = Scan::default();
        let worker = scan.clone();
        let snapshots = self.snapshots.clone();
        let path = location.path.clone();
        let job = cx.background_spawn(async move {
            // Even a Space measurement must produce the tree for the side preview.
            let report = snapshots.scan(&location, &worker, true)?;
            let counts = preview::counts(&report);
            Ok::<_, std::io::Error>((report, counts))
        });
        let ticker = cx.spawn(async move |pane, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                if pane
                    .update(cx, |pane, cx| {
                        if pane.on_folder() {
                            cx.emit(PaneEvent::Selection);
                        }
                        cx.notify()
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        self.scan = Some(SizeJob {
            path,
            show_map,
            scan: scan.clone(),
            started: std::time::Instant::now(),
            _ticker: ticker,
        });
        cx.spawn(async move |pane, cx| {
            let result = job.await;
            let _ = pane.update(cx, |pane, cx| {
                if scan.is_cancelled() {
                    return;
                }
                let Some(job) = pane.scan.take() else { return };
                match result {
                    Ok((report, counts)) => pane.finish_scan(&job, report, counts, cx),
                    Err(e) => {
                        let error = format!("{} · {e}", label("failed"));
                        pane.sizes.errors.insert(job.path.clone(), error.clone());
                        pane.report = Some(error);
                    }
                }
                pane.next_measurement(cx);
                if pane.on_folder() {
                    cx.emit(PaneEvent::Selection);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_scan(
        &mut self,
        job: &SizeJob,
        report: Report,
        counts: preview::Counts,
        cx: &mut Context<Self>,
    ) {
        let report = Arc::new(report);
        self.partial = PartialScan::new(&job.path, &report, 0);
        self.snapshots
            .insert(self.folder.at(job.path.clone()), report.clone());
        self.sizes.record(&report, counts);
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
        } else if self.folder.path.starts_with(&job.path) {
            let cursor = self.current().map(|e| e.path.clone());
            self.entries.append(&mut self.hidden);
            self.restore_sizes();
            self.refilter(cursor, cx);
        }
        self.sizes_changed(cx);
        if job.show_map && self.ready() {
            if job.path == self.folder.path && !report.nodes.is_empty() {
                self.map = Some(SizeMap::new(&self.entries, report, 0, self.options));
            } else {
                self.start_scan(self.folder.clone(), true, cx);
            }
        }
    }

    fn sizes_changed(&mut self, cx: &mut Context<Self>) {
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
        let overlaps =
            |path: &Path| changed.path.starts_with(path) || path.starts_with(&changed.path);
        let cached = self.snapshots.get(&self.folder).is_some();
        let removed = self.snapshots.invalidate(changed);
        self.sizes.errors.retain(|p, _| !overlaps(p));
        self.sizes.queue.retain(|p| !overlaps(p));
        if self.scan.as_ref().is_some_and(|job| overlaps(&job.path)) {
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
