//! Folder quick view consumes the same measurements as the listing and size map.
use super::*;
use gpui_kit::component::scroll::ScrollableElement;
use std::{sync::Weak, time::Instant};

#[derive(Default)]
pub(crate) struct Measurements {
    // Never publish a detached analysis into a cache invalidated during its run.
    pub(super) runs: traversal::Traversals,
    pub(super) queue: VecDeque<PathBuf>,
    pub(super) errors: HashMap<PathBuf, String>,
    pub(super) stats: Vec<Statistics>,
    pub(crate) map_after_open: Option<PathBuf>,
}

pub(super) type Counts = HashMap<usize, (usize, usize)>;

#[derive(Clone)]
pub(super) struct Statistics {
    tree: Weak<Report>,
    counts: Arc<Counts>,
    completed: Instant,
}

/// Analyzer trees put parents before children. Fold the counts only once,
/// on the worker, so moving the cursor over a large subtree is inexpensive.
pub(super) fn counts(report: &Report) -> Counts {
    let mut counts = Counts::new();
    for (id, node) in report.nodes.iter().enumerate().rev() {
        let Some(parent) = node.parent else { continue };
        let (files, folders) = counts.get(&id).copied().unwrap_or_default();
        let entry = counts.entry(parent).or_default();
        entry.0 += files + usize::from(node.kind == Kind::File);
        entry.1 += folders + usize::from(node.kind == Kind::Folder);
    }
    counts
}

impl Measurements {
    pub(super) fn counts_for(&self, tree: &Arc<Report>) -> Option<Arc<Counts>> {
        self.stats
            .iter()
            .find(|s| s.tree.as_ptr() == Arc::as_ptr(tree))
            .map(|s| s.counts.clone())
    }

    pub(super) fn record_shared(&mut self, tree: &Arc<Report>, counts: Arc<Counts>) {
        self.stats.retain(|s| s.tree.strong_count() > 0);
        self.stats.push(Statistics {
            tree: Arc::downgrade(tree),
            counts,
            completed: Instant::now(),
        });
    }

    pub(crate) fn leave(&mut self, to: &Path) {
        self.errors.clear();
        self.queue.retain(|path| path.parent() == Some(to));
    }
}

impl FilePane {
    pub(crate) fn measurement_pending(&self, path: &Path) -> bool {
        self.scan.as_ref().is_some_and(|job| job.path == path)
            || self.sizes.queue.iter().any(|p| p == path)
    }

    fn queued(&self, path: &Path) -> bool {
        self.sizes.queue.iter().any(|p| p == path)
    }

    pub(crate) fn size_state(&self, entry: &Entry) -> Option<String> {
        if entry.kind != Kind::Folder {
            return None;
        }
        if self.queued(&entry.path) {
            return Some(label("usage.folder.queued"));
        }
        if let Some(error) = self.sizes.errors.get(&entry.path) {
            return Some(error.clone());
        }
        if let Some(job) = self.scan.as_ref().filter(|job| job.path == entry.path) {
            if job.scan.method() == ScanMethod::SshDu {
                return Some("du…".into());
            }
            return Some(format!(
                "… {}",
                format_size(job.scan.progress().bytes, self.options.exact_bytes)
            ));
        }
        if let Some(bytes) = entry.size {
            let location = self.folder.at(entry.path.clone());
            let incomplete = if let Some((report, root)) = self.snapshots.get(&location) {
                !report.nodes[root].complete
            } else {
                self.snapshots
                    .total(&location)
                    .is_some_and(|report| report.progress.skipped != 0)
            };
            if !incomplete {
                return None;
            }
            return Some(format!(
                "≥ {}",
                format_size(bytes, self.options.exact_bytes)
            ));
        }
        None
    }

    pub(crate) fn measure_marked_folders(
        &mut self,
        paths: impl IntoIterator<Item = PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.options.folder_space != FolderSpace::MarkAndMeasure
            || (self.folder.source.is_remote() && !self.options.auto_measure_remote)
            || !self.ready()
            || self.nested_map_selection()
        {
            return;
        }
        let mut changed = false;
        for path in paths {
            if self.marked.contains(&path) && !self.measurement_pending(&path) {
                self.enqueue_measurement(path, false, cx);
                changed = true;
            }
        }
        if changed {
            cx.emit(PaneEvent::Selection);
            cx.notify();
        }
    }

    pub(super) fn request_measurement(
        &mut self,
        path: PathBuf,
        refresh: bool,
        cx: &mut Context<Self>,
    ) {
        if self.measurement_pending(&path)
            || (!self.on_folder() && !self.on_parent())
            || self.cursor_path() != Some(&path)
        {
            return;
        }
        self.enqueue_measurement(path, refresh, cx);
        cx.emit(PaneEvent::Selection);
        cx.notify();
    }

    fn enqueue_measurement(&mut self, path: PathBuf, refresh: bool, cx: &mut Context<Self>) {
        let location = self.folder.at(path.clone());
        if refresh {
            self.invalidate_sizes(&location, cx);
        }
        self.sizes.errors.remove(&path);
        if self.scan.is_none() {
            self.start_scan(location, false, cx);
        } else if self.snapshots.get(&location).is_none()
            && self.snapshots.total(&location).is_none()
        {
            self.sizes.queue.push_back(path);
        }
    }

    pub(super) fn next_measurement(&mut self, cx: &mut Context<Self>) {
        while self.scan.is_none() && self.map.is_none() {
            let Some(path) = self.sizes.queue.pop_front() else {
                return;
            };
            if path == self.folder.path || path.parent() == Some(&self.folder.path) {
                self.start_scan(self.folder.at(path), false, cx);
            }
        }
    }

    pub(crate) fn stop_measurement(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.measurement_pending(path) {
            return;
        }
        if self.scan.as_ref().is_some_and(|job| job.path == path) {
            self.scan = None;
        }
        self.sizes.queue.retain(|p| p != path);
        self.sizes
            .errors
            .insert(path.to_owned(), label("status.cancelled"));
        self.next_measurement(cx);
        cx.emit(PaneEvent::Selection);
        cx.notify();
    }

    fn open_measured(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.on_folder()
            || self.current().is_none_or(|e| e.path != path)
            || self.blocked_by_lock(&self.folder.at(path.to_owned()), cx)
        {
            return;
        }
        self.sizes.map_after_open = Some(path.to_owned());
        self.go_to(path.to_owned(), cx);
    }

    /// The workspace uses this element in the same slot as its file viewer.
    /// No recursive I/O is triggered by rendering or by moving the cursor.
    pub fn folder_preview(source: &Entity<Self>, cx: &App) -> Option<AnyElement> {
        let pane = source.read(cx);
        let theme = cx.theme();
        let header = div()
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_2()
            .bg(theme.list_head);
        if pane.on_parent() {
            let path = pane
                .folder
                .path
                .parent()
                .map_or_else(|| label("drives.all").into(), |path| pane.path_label(path));
            return Some(
                header
                    .child(format!("[..] · {}", label("navigation.up")))
                    .child(path)
                    .into_any_element(),
            );
        }
        let entry = pane.current().filter(|_| pane.on_folder())?;
        let path = entry.path.clone();
        let title = pane.entry_name(&path, true);
        let header = header
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(pane.path_label(&path)),
            );
        let mut info = div()
            .id("folder-preview")
            .test_support()
            .role(Role::Status)
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .min_w_0();
        let pending = pane.measurement_pending(&path);
        let location = pane.folder.at(path.clone());
        let cached = pane.snapshots.get(&location);
        let mut details = false;
        let mut refresh = false;
        if let Some(job) = pane.scan.as_ref().filter(|job| job.path == path) {
            let progress = job.scan.progress();
            info = info
                .child(
                    method_label(job.scan.method())
                        .unwrap_or_else(|| label("usage.folder.running")),
                )
                .when_some(scan_reason(job.scan.notes()), |d, text| {
                    d.child(scan_note("folder-scan-note", text, cx))
                })
                .child(
                    div()
                        .text_lg()
                        .child(format_size(progress.bytes, pane.options.exact_bytes)),
                )
                .child(format!(
                    "{} {} · {} {}",
                    label("files.title"),
                    progress.files,
                    label("files.folders.tree"),
                    progress.folders
                ))
                .child(format!(
                    "{} {} {}",
                    label("usage.folder.elapsed"),
                    job.started.elapsed().as_secs(),
                    label("usage.folder.seconds")
                ));
        } else if pending {
            info = info.child(label("usage.folder.queued"));
        } else if let Some(error) = pane.sizes.errors.get(&path) {
            info = info.child(div().text_color(theme.danger).child(error.clone()));
        } else if let Some((report, root)) = &cached {
            info = info
                .children(method_label(report.method))
                .when_some(scan_reason(report.notes), |d, text| {
                    d.child(scan_note("folder-scan-note", text, cx))
                });
            let node = &report.nodes[*root];
            info = info.child(
                div()
                    .text_lg()
                    .child(format_size(node.bytes, pane.options.exact_bytes)),
            );
            if let Some(stats) = pane
                .sizes
                .stats
                .iter()
                .find(|s| s.tree.as_ptr() == Arc::as_ptr(report))
            {
                let (files, folders) = stats.counts.get(root).copied().unwrap_or_default();
                info = info
                    .child(format!(
                        "{} {files} · {} {folders}",
                        label("files.title"),
                        label("files.folders.tree")
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "{} · {} {}",
                                label("usage.folder.age"),
                                stats.completed.elapsed().as_secs(),
                                label("usage.folder.seconds_ago")
                            )),
                    );
            }
            if !node.complete {
                info = info.child(
                    div()
                        .text_color(theme.danger)
                        .child(label("usage.folder.partial")),
                );
            }
            details = true;
            refresh = true;
        } else if let Some(report) = pane.snapshots.total(&location) {
            info = info
                .children(method_label(report.method))
                .when_some(scan_reason(report.notes), |d, text| {
                    d.child(scan_note("folder-scan-note", text, cx))
                });
            let progress = report.progress;
            info = info
                .child(
                    div()
                        .text_lg()
                        .child(format_size(progress.bytes, pane.options.exact_bytes)),
                )
                .child(format!(
                    "{} {} · {} {}",
                    label("files.title"),
                    progress.files,
                    label("files.folders.tree"),
                    progress.folders.saturating_sub(1)
                ));
            if progress.skipped != 0 {
                info = info.child(
                    div()
                        .text_color(theme.danger)
                        .child(label("usage.folder.partial")),
                );
            }
            details = true;
            refresh = true;
        } else {
            info = info.child(if entry.size.is_some() {
                label("usage.folder.expired")
            } else {
                label("usage.folder.idle")
            });
        }
        if pane.folder.source.is_remote() && !pending && !details {
            info = info.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(label("usage.folder.remote_hint")),
            );
        }
        let in_tab = pane.activities.in_tabs();
        details = (details || in_tab) && crate::ActivityKind::Space.enabled();
        let owner = source.downgrade();
        let target = path.clone();
        let action = Button::new("folder-measure")
            .small()
            .label(label(if pending {
                "usage.folder.stop"
            } else if refresh {
                "usage.folder.recalculate"
            } else {
                "usage.folder.calculate"
            }))
            .on_click(move |_, _, cx| {
                let _ = owner.update(cx, |pane, cx| {
                    if pending {
                        pane.stop_measurement(&target, cx);
                    } else {
                        pane.request_measurement(target.clone(), refresh, cx);
                    }
                });
            });
        let owner = source.downgrade();
        info = info.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(action)
                .when(details, |d| {
                    d.child(
                        Button::new("folder-details")
                            .small()
                            .label(label(if in_tab {
                                "usage.analysis.open_tab"
                            } else {
                                "usage.folder.details"
                            }))
                            .on_click(move |_, win, cx| {
                                let _ = owner.update(cx, |pane, cx| {
                                    if pane.activities.in_tabs() {
                                        if pane.current().is_some_and(|e| e.path == path) {
                                            pane.open_analysis(true, win, cx);
                                        }
                                    } else {
                                        pane.open_measured(&path, cx);
                                    }
                                });
                            }),
                    )
                }),
        );
        if details && let Some((report, root)) = cached {
            let folder = &report.nodes[root];
            for &id in folder.children.iter().take(8) {
                let node = &report.nodes[id];
                let width = node.bytes as f32 / folder.bytes.max(1) as f32;
                info = info.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .child(
                                    div()
                                        .truncate()
                                        .min_w_0()
                                        .flex_1()
                                        .child(node.name.to_string_lossy().into_owned()),
                                )
                                .child(format_size(node.bytes, false)),
                        )
                        .child(
                            div().h_1().w_full().rounded_sm().bg(theme.muted).child(
                                div()
                                    .h_full()
                                    .rounded_sm()
                                    .w(relative(width.clamp(0., 1.)))
                                    .bg(theme.primary),
                            ),
                        ),
                );
            }
        }
        Some(
            div()
                .size_full()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .text_sm()
                .bg(theme.background)
                .child(header)
                .child(div().flex_1().min_h_0().overflow_y_scrollbar().child(info))
                .into_any_element(),
        )
    }
}
