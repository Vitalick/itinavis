use super::*;
use crate::{Kind, RowStatus, Snapshots};
use std::{
    io::Read,
    path::PathBuf,
    sync::{Mutex, atomic::AtomicUsize},
    time::Instant,
};

struct Remote {
    started: mpsc::Sender<String>,
    gate: AtomicUsize,
    checked: Mutex<Vec<PathBuf>>,
}

#[test]
fn ssh_summary_does_not_list_descendants_and_detailed_maps_use_the_tree() {
    use itinavis_files::FolderSummary;
    struct Server;
    impl FileSource for Server {
        fn is_remote(&self) -> bool {
            true
        }
        fn parallel_tree_reads(&self) -> bool {
            true
        }
        fn du_summary(
            &self,
            root: &Path,
            check: &dyn Fn() -> io::Result<()>,
        ) -> io::Result<Option<FolderSummary>> {
            check()?;
            assert_ne!(root, Path::new("map"));
            if root == Path::new("cancel") {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok((root == Path::new("quick")).then_some(FolderSummary {
                bytes: 101,
                files: 8,
                folders: 3,
                skipped: 0,
            }))
        }
        fn flat_tree(
            &self,
            root: &Path,
            _: &dyn Fn() -> io::Result<()>,
        ) -> io::Result<Option<TreeListing>> {
            assert!(root == Path::new("map") || root == Path::new("fallback"));
            Ok(Some(TreeListing::from([(root.into(), vec![])])))
        }
        fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
            panic!("unexpected directory walk")
        }
        fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
            panic!("no file downloads")
        }
    }
    let root = Location {
        source: Arc::new(Server),
        path: "quick".into(),
    };
    let scan = Scan::default();
    let report = Snapshots::default().scan(&root, &scan, false).unwrap();
    assert_eq!(scan.method(), ScanMethod::SshDu);
    assert_eq!(report.method, scan.method());
    assert_eq!(scan.progress().bytes, 101);
    assert!(report.nodes.is_empty());
    for (name, details) in [("map", true), ("fallback", false)] {
        let report = Snapshots::default()
            .scan(&root.at(name.into()), &Scan::default(), details)
            .unwrap();
        assert_eq!(report.method, ScanMethod::SshFind);
        assert_eq!(report.notes.detailed, details);
        assert_eq!(
            report.notes.du,
            (!details).then_some(itinavis_files::ScanFailure::Unreported)
        );
        assert_eq!(!report.nodes.is_empty(), details);
    }
    let result = Snapshots::default().scan(&root.at("cancel".into()), &Scan::default(), false);
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
}

impl FileSource for Remote {
    fn is_remote(&self) -> bool {
        true
    }

    fn parallel_tree_reads(&self) -> bool {
        true
    }

    fn is_link(&self, path: &Path) -> io::Result<bool> {
        self.checked.lock().unwrap().push(path.into());
        Ok(path.ends_with("changed"))
    }

    fn list_checked(
        &self,
        folder: &Path,
        check: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Vec<Entry>> {
        check()?;
        if folder == Path::new("root") {
            return Ok(
                ["changed", "denied", "0", "1", "2", "3", "4", "5", "6", "7"]
                    .into_iter()
                    .map(|name| Entry::posix(folder.join(name), Kind::Folder, None))
                    .collect(),
            );
        }
        let name = folder.file_name().unwrap().to_string_lossy();
        self.started.send(name.to_string()).unwrap();
        let start = Instant::now();
        while self.gate.load(Ordering::Acquire) < if name == "7" { 1 } else { 2 } {
            check()?;
            if start.elapsed() > Duration::from_secs(5) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(1));
        }
        if name == "denied" {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut entries = vec![Entry::posix(folder.join("file"), Kind::File, Some(9))];
        if name == "7" {
            entries.push(Entry::posix(folder.join("nested"), Kind::Folder, None));
        }
        Ok(entries)
    }

    fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
        panic!("use the checked listing")
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        panic!("no file downloads")
    }
}

#[test]
fn four_in_flight_reads_refill_independently_and_respect_cancellation() {
    for (details, cancel) in [(false, false), (true, false), (true, true)] {
        let (started, requests) = mpsc::channel();
        let source = Arc::new(Remote {
            started,
            gate: AtomicUsize::new(0),
            checked: Mutex::default(),
        });
        let root = Location {
            source: source.clone(),
            path: "root".into(),
        };
        let scan = Scan::default();
        let result = thread::scope(|scope| {
            let worker = scope.spawn(|| Snapshots::default().scan(&root, &scan, details));
            let next = || requests.recv_timeout(Duration::from_secs(3)).unwrap();
            let mut first = [next(), next(), next(), next()];
            first.sort();
            assert_eq!(first, ["4", "5", "6", "7"]);
            assert!(requests.try_recv().is_err());
            if details {
                for i in 0..4 {
                    assert_eq!(scan.row(i).unwrap().status, RowStatus::Running);
                }
                assert_eq!(scan.row(4).unwrap().status, RowStatus::Pending);
            }
            if cancel {
                scan.cancel();
            } else {
                source.gate.store(1, Ordering::Release);
                // Only 7 can return. Its slot must refill before 4, 5 and 6.
                assert_eq!(next(), "3");
                source.gate.store(2, Ordering::Release);
            }
            worker.join().unwrap()
        });
        if cancel {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
            assert!(requests.try_recv().is_err());
            assert_eq!(scan.progress().bytes, 0);
            continue;
        }
        let report = result.unwrap();
        assert_eq!(report.progress.bytes, 81);
        assert_eq!(report.progress.skipped, 2);
        assert_eq!(report.progress.folders, 10);
        assert_eq!(source.checked.lock().unwrap().len(), 12);
        assert!(!requests.try_iter().any(|name| name == "changed"));
        if details {
            assert_eq!(report.nodes[0].bytes, report.progress.bytes);
            assert_eq!(scan.row(0).unwrap().bytes, 18);
            assert_eq!(scan.row(8).unwrap().status, RowStatus::Partial);
            assert_eq!(scan.row(9).unwrap().status, RowStatus::Partial);
        } else {
            assert!(report.nodes.is_empty());
            assert_eq!(scan.row_count(), 0);
        }
    }
}

struct Flat {
    parallel: bool,
    exports: AtomicUsize,
    links: Mutex<Vec<PathBuf>>,
}

impl FileSource for Flat {
    fn is_remote(&self) -> bool {
        true
    }

    fn parallel_tree_reads(&self) -> bool {
        self.parallel
    }

    fn flat_tree(
        &self,
        _: &Path,
        _: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Option<TreeListing>> {
        self.exports.fetch_add(1, Ordering::Relaxed);
        Ok(Some(HashMap::from([
            ("root".into(), self.list(Path::new("root"))?),
            (
                "root/a".into(),
                vec![Entry::posix("root/a/data".into(), Kind::File, Some(12))],
            ),
        ])))
    }

    fn is_link(&self, path: &Path) -> io::Result<bool> {
        self.links.lock().unwrap().push(path.into());
        Ok(path.ends_with("alias"))
    }

    fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
        assert_eq!(path, Path::new("root"), "must reuse the child snapshot");
        let mut known_link = Entry::posix(path.join("known-link"), Kind::Other, None);
        known_link.metadata.symlink = Some(true);
        Ok(vec![
            Entry::posix(path.join("a"), Kind::Folder, None),
            known_link,
            Entry::posix(path.join("alias"), Kind::Other, None),
        ])
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        unreachable!()
    }
}

#[test]
fn only_opted_in_flat_trees_skip_per_folder_probes_and_avoid_export_on_cache_hits() {
    for parallel in [false, true] {
        let source = Arc::new(Flat {
            parallel,
            exports: AtomicUsize::new(0),
            links: Mutex::default(),
        });
        let root = Location {
            source: source.clone(),
            path: "root".into(),
        };
        let child = root.at(root.path.join("a"));
        let mut snapshots = Snapshots::default();
        let run = |snapshots: &Snapshots, path: &Location| {
            snapshots.scan(path, &Scan::default(), true).unwrap()
        };
        assert_eq!(run(&snapshots, &root).progress.bytes, 12);
        let probes = std::mem::take(&mut *source.links.lock().unwrap());
        assert!(probes.iter().any(|p| p.ends_with("alias")));
        assert_eq!(probes.len(), if parallel { 1 } else { 3 });
        let cached = run(&snapshots, &child);
        snapshots.insert(child, Arc::new(cached));
        source.links.lock().unwrap().clear();
        let report = run(&snapshots, &root);
        assert_eq!(report.progress.bytes, 12);
        assert_eq!(report.notes.cached_branches, parallel);
        assert_eq!(report.progress.skipped, 0);
        assert_eq!(
            source.exports.load(Ordering::Relaxed),
            if parallel { 2 } else { 3 }
        );
        assert_eq!(source.links.lock().unwrap().len(), 3);
    }
}

#[test]
fn configured_pool_limits_in_flight_requests() {
    let (started, requests) = mpsc::channel();
    let source = Arc::new(Remote {
        started,
        gate: AtomicUsize::new(0),
        checked: Mutex::default(),
    });
    let root = Location {
        source: source.clone(),
        path: "root".into(),
    };
    let scan = Scan::with_threads(2);
    thread::scope(|scope| {
        let handle = scope.spawn(|| Snapshots::default().scan(&root, &scan, true));
        for _ in 0..2 {
            requests.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        assert_eq!(scan.row(2).unwrap().status, RowStatus::Pending);
        assert!(requests.try_recv().is_err());
        source.gate.store(2, Ordering::Release);
        handle.join().unwrap().unwrap();
    });
}
