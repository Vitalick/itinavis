//! A detailed walk keeps one live row per immediate child. Only the walker
//! folds listings into the report, even when several reads are in flight.
use super::{Kind, Node, OsString, Pending, Progress, Report, Scan, ScanMethod, io};
use itinavis_files::TreeUpdate;
use std::{collections::HashMap, sync::MutexGuard};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStatus {
    Pending,
    Running,
    Complete,
    Partial,
}

/// Bytes already accounted for, never an estimate of the final total.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanRow {
    pub name: OsString,
    pub kind: Kind,
    pub bytes: u64,
    pub status: RowStatus,
}

#[derive(Debug)]
struct Branch {
    row: ScanRow,
    remaining: usize,
    partial: bool,
}

impl Branch {
    fn measured(node: &Node) -> Self {
        Self {
            row: ScanRow {
                name: node.name.clone(),
                kind: node.kind,
                bytes: node.bytes,
                status: if node.complete {
                    RowStatus::Complete
                } else {
                    RowStatus::Partial
                },
            },
            remaining: 0,
            partial: !node.complete,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Live {
    method: ScanMethod,
    notes: super::ScanNotes,
    incoming: Option<Incoming>,
    progress: Progress,
    rows: Vec<Branch>,
    /// Which branch receives increments from the current listing.
    active: Option<usize>,
}

// Keep unverified provider data separate from the report. The regular
// walker still accounts for every byte exactly once after validation.
#[derive(Debug, Default)]
struct Incoming {
    index: HashMap<String, usize>,
    rows: Vec<TreeUpdate>,
    progress: Progress,
}

impl Incoming {
    fn update(&mut self, next: TreeUpdate) {
        let p = &mut self.progress;
        if self.rows.is_empty() {
            p.folders = 1;
        }
        let existing = self.index.get(&next.name).copied();
        if let Some(i) = existing {
            let old = &self.rows[i];
            p.bytes = p.bytes.saturating_sub(old.bytes);
            p.files = p.files.saturating_sub(old.files);
            p.folders = p.folders.saturating_sub(old.folders);
        }
        p.bytes = p.bytes.saturating_add(next.bytes);
        p.files = p.files.saturating_add(next.files);
        p.folders = p.folders.saturating_add(next.folders);
        if let Some(i) = existing {
            self.rows[i] = next;
        } else {
            self.index.insert(next.name.clone(), self.rows.len());
            self.rows.push(next);
        }
    }
}

impl Live {
    fn publish(&mut self, progress: Progress) {
        if let Some(index) = self.active {
            let branch = &mut self.rows[index];
            // Report totals are checked and monotonic. A large folder may
            // publish many times before all its entries have been consumed.
            branch.row.bytes += progress.bytes - self.progress.bytes;
            branch.partial |= progress.skipped > self.progress.skipped;
        }
        self.progress = progress;
    }
}

impl Scan {
    fn live(&self) -> MutexGuard<'_, Live> {
        self.0.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn set_method(&self, method: ScanMethod, notes: super::ScanNotes) {
        let mut live = self.live();
        live.method = method;
        live.notes = notes;
    }

    pub fn notes(&self) -> super::ScanNotes {
        self.live().notes
    }

    pub fn method(&self) -> ScanMethod {
        self.live().method
    }

    pub fn progress(&self) -> Progress {
        let live = self.live();
        live.incoming.as_ref().map_or(live.progress, |s| s.progress)
    }

    pub(super) fn receive(&self, update: TreeUpdate) {
        self.live().incoming.get_or_insert_default().update(update);
    }

    pub(super) fn clear_incoming(&self) {
        let old = self.live().incoming.take();
        drop(old);
    }

    /// Publish an inexpensive snapshot, never holding the lock across I/O.
    pub fn publish(&self, progress: Progress) {
        self.live().publish(progress);
    }

    /// Summary scans do not allocate rows. A detailed walk publishes its
    /// immediate children after the root listing, before entering any of them.
    pub fn row_count(&self) -> usize {
        let live = self.live();
        live.incoming
            .as_ref()
            .map_or(live.rows.len(), |s| s.rows.len())
    }

    /// Copy only sort keys. The UI can sort outside the traversal lock.
    pub fn row_sizes(&self) -> Vec<u64> {
        let live = self.live();
        if let Some(incoming) = &live.incoming {
            incoming.rows.iter().map(|r| r.bytes).collect()
        } else {
            live.rows.iter().map(|r| r.row.bytes).collect()
        }
    }

    /// Fetch only the visible rows. Row indices remain stable during the walk.
    pub fn row(&self, index: usize) -> Option<ScanRow> {
        let live = self.live();
        let mut row = if let Some(incoming) = &live.incoming {
            let item = incoming.rows.get(index)?;
            ScanRow {
                name: item.name.as_str().into(),
                kind: item.kind,
                bytes: item.bytes,
                status: if item.complete {
                    RowStatus::Complete
                } else {
                    RowStatus::Running
                },
            }
        } else {
            live.rows.get(index)?.row.clone()
        };
        if self.is_cancelled() && row.status == RowStatus::Running {
            row.status = RowStatus::Partial;
        }
        Some(row)
    }

    pub(super) fn start_rows(&self, pending: &mut [Pending], report: &Report) -> io::Result<()> {
        let files = &report.nodes[0].children;
        let mut rows = Vec::with_capacity(pending.len() + files.len());
        for item in pending.iter_mut().rev() {
            self.check()?;
            item.row = Some(rows.len());
            rows.push(Branch {
                row: ScanRow {
                    name: item.directory.path.file_name().unwrap_or_default().into(),
                    kind: Kind::Folder,
                    bytes: 0,
                    status: RowStatus::Pending,
                },
                remaining: 1,
                partial: false,
            });
        }
        for &id in files {
            self.check()?;
            rows.push(Branch::measured(&report.nodes[id]));
        }
        let mut live = self.live();
        live.progress = report.progress;
        live.rows = rows;
        Ok(())
    }

    /// The external helper only supplies per-entry values during CSV import.
    pub(super) fn exported_row(&self, node: &Node) {
        let mut branch = Branch::measured(node);
        if node.kind == Kind::Folder {
            // Descendants can still expose omissions in a reported total.
            branch.row.status = RowStatus::Running;
        }
        self.live().rows.push(branch);
    }

    pub(super) fn verify_exported_folder(&self, index: usize, complete: bool) {
        self.live().rows[index].row.status = if complete {
            RowStatus::Complete
        } else {
            RowStatus::Partial
        };
    }

    /// Prefetch can mark several branches busy without changing which
    /// branch receives the bytes of a listing being processed.
    pub(super) fn start_row(&self, row: Option<usize>) {
        if let Some(index) = row {
            self.live().rows[index].row.status = RowStatus::Running;
        }
    }

    pub(super) fn processing(&self, row: Option<usize>) {
        if let Some(index) = row {
            let mut live = self.live();
            live.active = row;
            live.rows[index].row.status = RowStatus::Running;
        }
    }

    pub(super) fn end_row(&self, progress: Progress, queued: usize, partial: bool) {
        let mut live = self.live();
        live.publish(progress);
        if let Some(index) = live.active.take() {
            let branch = &mut live.rows[index];
            branch.remaining = branch.remaining - 1 + queued;
            branch.partial |= partial;
            if branch.remaining == 0 {
                branch.row.status = if branch.partial {
                    RowStatus::Partial
                } else {
                    RowStatus::Complete
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Entry;

    #[test]
    fn provisional_updates_replace_totals_and_are_discarded_on_fallback() {
        let scan = super::Scan::default();
        for (name, bytes) in [("a", 16), ("b", 32), ("a", 20)] {
            scan.receive(super::TreeUpdate {
                name: name.into(),
                kind: super::Kind::Folder,
                bytes,
                files: 1,
                folders: 1,
                complete: bytes == 20,
            });
        }
        assert_eq!((scan.progress().bytes, scan.progress().files), (52, 2));
        assert_eq!(scan.row_count(), 2);
        assert_eq!(scan.row(0).unwrap().status, super::RowStatus::Complete);
        assert_eq!(scan.row(1).unwrap().status, super::RowStatus::Running);
        scan.clear_incoming();
        assert_eq!(scan.progress(), super::Progress::default());
        assert_eq!(scan.row_count(), 0);
    }

    #[test]
    fn interleaved_branches_charge_only_the_listing_being_processed() {
        let scan = Scan::default();
        let mut report = Report::default();
        let folder = |s: &str| Entry::posix(s.into(), Kind::Folder, None);
        report.add_node(None, &folder("root"));
        let mut pending = ["root/b", "root/a"].map(|s| Pending {
            directory: folder(s),
            #[cfg(unix)]
            physical: None,
            parent: Some(0),
            row: None,
        });
        scan.start_rows(&mut pending, &report).unwrap();
        let [b, a] = pending.map(|item| item.row);
        scan.start_row(a);
        scan.start_row(b);
        let mut total = Progress::default();
        scan.processing(a);
        total.bytes += 7;
        scan.publish(total);
        assert_eq!(scan.row(0).unwrap().bytes, 7);
        assert_eq!(scan.row(1).unwrap().bytes, 0);
        scan.end_row(total, 1, false);
        scan.processing(b);
        total.bytes += 5;
        scan.end_row(total, 0, false);
        assert_eq!(scan.row(0).unwrap().status, RowStatus::Running);
        assert_eq!(scan.row(1).unwrap().status, RowStatus::Complete);
        scan.processing(a);
        total.bytes += 2;
        scan.end_row(total, 0, false);
        let first = scan.row(0).unwrap();
        assert_eq!((first.bytes, first.status), (9, RowStatus::Complete));
        assert_eq!(scan.row(1).unwrap().bytes, 5);
        assert_eq!(scan.progress().bytes, 14);
    }
}
