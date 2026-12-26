use super::*;
use itinavis_files::FileSource;
use std::{fs, io::Read, path::Path};

#[test]
fn quick_totals_never_build_a_map_or_run_an_external_provider() {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let child = root.at(root.path.join("a"));
    let nested = child.at(child.path.join("b"));
    fs::create_dir_all(&nested.path).unwrap();
    fs::write(nested.path.join("data"), b"abcd").unwrap();
    let mut scans = Snapshots::default();
    let fast = Arc::new(scans.scan(&child, &Scan::default(), false).unwrap());
    let command = command::SizeCommand(root.path.join("does-not-exist"));
    let direct = command.analyze(&child, &Scan::default()).unwrap();
    assert_eq!(fast.progress, direct.progress);
    assert_eq!(fast.progress.bytes, 4);
    assert!(fast.nodes.is_empty() && fast.sizes.is_empty());
    assert_eq!(fast.nodes.capacity(), 0);
    assert_eq!(fast.sizes.capacity(), 0);
    assert_eq!(fast.omitted.capacity(), 0);
    scans.insert(child.clone(), fast.clone());
    assert!(scans.get(&child).is_none());
    assert!(scans.total(&nested).is_none());
    assert!(Arc::ptr_eq(&fast, &scans.total(&child).unwrap()));
    let mut rows = root.source.list(&root.path).unwrap();
    scans.fill_sizes(&root, &mut rows);
    assert_eq!(rows[0].size, Some(4));
    assert!(scans.invalidate(&nested));
    assert!(scans.total(&child).is_none());
    scans.insert(child.clone(), fast.clone());
    let tree = Arc::new(FolderSize.breakdown(&root, &Scan::default()).unwrap());
    scans.insert(root.clone(), tree);
    scans.insert(child.clone(), fast);
    assert!(scans.total(&child).is_none());
    let (tree, id) = scans.get(&nested).unwrap();
    assert_eq!(tree.nodes[id].bytes, 4);
}

#[test]
fn large_flat_folder_retains_no_entries_or_snapshot_allocations() {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    for i in 0..300 {
        fs::write(root.path.join(i.to_string()), [0; 31]).unwrap();
    }
    let scan = Scan::default();
    let report = size_analyzer().analyze(&root, &scan).unwrap();
    assert_eq!(report.progress, scan.progress());
    assert_eq!(report.progress.bytes, 300 * 31);
    assert_eq!(report.progress.files, 300);
    assert_eq!(scan.row_count(), 0);
    assert_eq!(report.nodes.capacity(), 0);
    assert_eq!(report.sizes.capacity(), 0);
    assert_eq!(report.omitted.capacity(), 0);
    assert_eq!(report.issues.capacity(), 0);
}
#[test]
#[ignore = "set ITINAVIS_SIZE_ANALYZER to the trusted CLI and run this timing test in release mode"]
fn compare_scanners_on_the_same_tree() {
    use std::time::Instant;

    let external = command::SizeCommand(std::env::var_os("ITINAVIS_SIZE_ANALYZER").unwrap().into());
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    for folder in 0..100 {
        let path = root.path.join(format!("folder {folder}"));
        fs::create_dir(&path).unwrap();
        for file in 0..100 {
            fs::write(path.join(format!("file {file}.txt")), [0; 128]).unwrap();
        }
    }
    for (name, analyzer) in [
        ("native", &FolderSize as &dyn Analyzer),
        ("external", &external),
    ] {
        let mut scans = Snapshots::default();
        let mut medians = Vec::new();
        for detailed in [false, true] {
            let mut timings = Vec::new();
            for _ in 0..5 {
                let scan = Scan::default();
                let start = Instant::now();
                let report = if detailed {
                    analyzer.breakdown(&root, &scan)
                } else {
                    analyzer.analyze(&root, &scan)
                }
                .unwrap();
                timings.push(start.elapsed());
                assert_eq!(report.progress.bytes, 1_280_000);
                assert_eq!(report.progress.files, 10_000);
                assert_eq!(report.progress.folders, 101);
                assert_eq!(report.progress.skipped, 0);
                if detailed {
                    assert_eq!(report.nodes.len(), 10_101);
                    scans.insert(root.clone(), Arc::new(report));
                }
            }
            timings.sort_unstable();
            medians.push(timings[2].as_secs_f64());
            eprintln!(
                "{name} detailed={detailed}: median {:?}, samples {timings:?}",
                timings[2]
            );
        }
        eprintln!(
            "{name} detail overhead vs summary: {:+.1}%",
            100. * (medians[1] / medians[0] - 1.)
        );
        let child = root.at(root.path.join("folder 50"));
        for (kind, location) in [("root", &root), ("subtree", &child)] {
            let mut timings = Vec::new();
            for _ in 0..5 {
                let start = Instant::now();
                for _ in 0..10_000 {
                    std::hint::black_box(scans.get(location).unwrap());
                }
                timings.push(start.elapsed() / 10_000);
            }
            timings.sort_unstable();
            eprintln!("{name} cached {kind}: median {:?} per lookup", timings[2]);
        }
    }
}

fn snapshot(report: &Report) -> Vec<(PathBuf, Kind, u64, bool)> {
    let mut entries = Vec::new();
    let mut pending = vec![0];
    while let Some(id) = pending.pop() {
        let node = &report.nodes[id];
        entries.push((
            report.relative_path(id),
            node.kind,
            node.bytes,
            node.complete,
        ));
        for &child in &node.children {
            assert_eq!(report.nodes[child].parent, Some(id));
            pending.push(child);
        }
    }
    assert_eq!(entries.len(), report.nodes.len());
    entries
}

#[test]
fn rescan_folders_replaces_only_the_marked_branches_and_folds_all_parents() {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    for path in ["a/b/c", "d/e", "keep"] {
        fs::create_dir_all(root.path.join(path)).unwrap();
        fs::write(root.path.join(path).join("data"), b"abc").unwrap();
    }
    let old = FolderSize.breakdown(&root, &Scan::default()).unwrap();
    let folder = |s: &str| {
        (0..old.nodes.len())
            .find(|&id| old.relative_path(id) == Path::new(s))
            .unwrap()
    };
    fs::create_dir(root.path.join("a/b/c/sub")).unwrap();
    fs::write(root.path.join("a/b/c/sub/new"), b"123456").unwrap();
    fs::remove_file(root.path.join("d/e/data")).unwrap();
    fs::write(root.path.join("keep/data"), b"changed but not selected").unwrap();
    let ids = [folder("a/b"), folder("a/b/c"), folder("d/e")].into();
    let scan = Scan::default();
    let updated = old.rescan_folders(&root, 0, &ids, &scan).unwrap();
    assert_eq!(scan.progress(), updated.progress);
    assert_eq!(old.progress.bytes, 9);
    assert_eq!(updated.progress.bytes, 12);
    assert_eq!(updated.sizes[std::ffi::OsStr::new("keep")], 3);
    fs::write(root.path.join("keep/data"), b"abc").unwrap();
    let full = FolderSize.breakdown(&root, &Scan::default()).unwrap();
    assert_eq!(updated.progress, full.progress);
    assert_eq!(updated.sizes, full.sizes);
    assert_eq!(snapshot(&updated), snapshot(&full));
    let child = root.at(root.path.join("a"));
    let subtree = old
        .rescan_folders(&child, folder("a"), &[folder("a/b")].into(), &scan)
        .unwrap();
    assert_eq!(
        snapshot(&subtree),
        snapshot(&FolderSize.breakdown(&child, &Scan::default()).unwrap())
    );
    scan.cancel();
    assert!(old.rescan_folders(&root, 0, &ids, &scan).is_err());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "Requires /private and its APFS Data volume path"]
fn rescan_folders_recognizes_the_same_directory_through_apfs_firmlinks() {
    let temp = tempfile::tempdir_in("/private/tmp").unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let data =
        root.at(Path::new("/System/Volumes/Data").join(root.path.strip_prefix("/").unwrap()));
    let shared = root.path.join("left/shared");
    let alias = data.path.join("left/shared");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir(root.path.join("right")).unwrap();
    assert_eq!(
        directories::directory_id(&shared).unwrap(),
        directories::directory_id(&alias).unwrap()
    );
    std::os::unix::fs::symlink(&alias, root.path.join("right/shared")).unwrap();
    fs::write(shared.join("one"), b"a").unwrap();
    let old = FolderSize.breakdown(&root, &Scan::default()).unwrap();

    fs::write(shared.join("one"), b"abcd").unwrap();
    fs::write(root.path.join("right/two"), b"xyz").unwrap();
    let selected = old.nodes[0].children.iter().copied().collect();
    let mut updated = old
        .rescan_folders(&data, 0, &selected, &Scan::default())
        .unwrap();
    let full = FolderSize.breakdown(&root, &Scan::default()).unwrap();
    assert_eq!(updated.progress, full.progress);
    assert_eq!(snapshot(&updated), snapshot(&full));
    let totals = updated.progress;
    assert_eq!((totals.bytes, totals.files, totals.folders), (7, 2, 4));
    // The link is excluded. A subsequent visit through the firmlink must also
    // recognize the directory already indexed through the Data volume.
    assert!(
        updated
            .directories
            .visit_directory(&shared, &mut HashMap::new())
            .unwrap()
            .is_none()
    );
}

#[test]
fn nested_folders_include_empty_ones_and_non_ascii_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    fs::create_dir_all(root.path.join("вложенная/empty")).unwrap();
    fs::write(root.path.join("вложенная/a"), [0; 257]).unwrap();
    fs::write(root.path.join("b"), [0; 10]).unwrap();
    fs::write(root.path.join("zero"), []).unwrap();
    let scan = Scan::default();
    let result = FolderSize.analyze(&root, &scan).unwrap();
    assert_eq!(
        result.progress,
        Progress {
            bytes: 267,
            files: 3,
            folders: 3,
            skipped: 0
        }
    );
    assert_eq!(scan.progress(), result.progress);
    assert!(result.issues.is_empty());
    assert!(result.sizes.is_empty());
    assert!(result.nodes.is_empty());
    let full = FolderSize.breakdown(&root, &Scan::default()).unwrap();
    assert_eq!(full.progress, result.progress);
    assert_eq!(full.sizes.len(), 3);
    assert_eq!(full.sizes[std::ffi::OsStr::new("вложенная")], 257);
    assert_eq!(full.sizes[std::ffi::OsStr::new("zero")], 0);
    assert_eq!(
        snapshot(&full),
        vec![
            ("".into(), Kind::Folder, 267, true),
            ("zero".into(), Kind::File, 0, true),
            ("b".into(), Kind::File, 10, true),
            ("вложенная".into(), Kind::Folder, 257, true),
            ("вложенная/empty".into(), Kind::Folder, 0, true),
            ("вложенная/a".into(), Kind::File, 257, true),
        ]
    );
}

#[test]
#[ignore = "set ITINAVIS_SIZE_ANALYZER to a trusted CLI supporting CSV export"]
fn external_scanner_matches_local_breakdown() {
    let program = std::env::var_os("ITINAVIS_SIZE_ANALYZER").unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().join("sample"),
    };
    fs::create_dir_all(root.path.join("Каталог, с пробелами/empty")).unwrap();
    fs::create_dir_all(root.path.join("Каталог, с пробелами/deeper")).unwrap();
    fs::write(root.path.join("Каталог, с пробелами/nested.dat"), [0; 1024]).unwrap();
    fs::write(
        root.path.join("Каталог, с пробелами/deeper/nested.dat"),
        [0; 1024],
    )
    .unwrap();
    fs::write(root.path.join("notes.txt"), [0; 1024]).unwrap();
    let external = command::SizeCommand(program.into());
    let report = external.breakdown(&root, &Scan::default()).unwrap();
    let native = FolderSize.breakdown(&root, &Scan::default()).unwrap();
    assert_eq!(native.progress, report.progress);
    assert_eq!(report.progress.bytes, 3072);
    assert_eq!(native.sizes, report.sizes);
    assert_eq!(snapshot(&native), snapshot(&report));
    assert_eq!(
        external.analyze(&root, &Scan::default()).unwrap().progress,
        native.progress
    );
    let mut scans = Snapshots::default();
    let report = Arc::new(report);
    scans.insert(root.clone(), report.clone());
    let child = root.at(root.path.join("Каталог, с пробелами/deeper"));
    let (tree, id) = scans.get(&child).unwrap();
    assert!(Arc::ptr_eq(&tree, &report));
    assert_eq!(tree.nodes[id].bytes, 1024);
    let outer = root.at(temp.path().into());
    let parent = scans.scan(&outer, &Scan::default(), true).unwrap();
    assert_eq!(parent.progress.bytes, report.progress.bytes);
    assert_eq!(parent.progress.folders, report.progress.folders + 1);
    assert_eq!(
        snapshot(&parent),
        snapshot(&FolderSize.breakdown(&outer, &Scan::default()).unwrap())
    );
}

#[test]
fn cached_sizes_are_invalidated_by_a_changed_listing_and_scoped_to_the_source() {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let child = root.at(root.path.join("sample"));
    fs::create_dir(&child.path).unwrap();
    let path = child.path.join("data");
    fs::write(&path, [0; 20]).unwrap();
    let mut scans = Snapshots::default();
    for add in [false, true] {
        let report = FolderSize.breakdown(&root, &Scan::default()).unwrap();
        scans.insert(root.clone(), Arc::new(report));
        assert!(
            scans
                .get(&Location {
                    source: Arc::new(LocalFiles),
                    path: root.path.clone()
                })
                .is_none()
        );
        scans.restore(&child, &mut child.source.list(&child.path).unwrap());
        assert!(scans.get(&root).is_some());
        fs::write(
            if add {
                child.path.join("other")
            } else {
                path.clone()
            },
            [0; 25],
        )
        .unwrap();
        scans.restore(&child, &mut child.source.list(&child.path).unwrap());
        assert!(scans.get(&root).is_none());
    }
}

#[test]
fn missing_root_fails_and_an_already_cancelled_scan_does_no_work() {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().join("missing"),
    };
    let scan = Scan::default();
    assert_eq!(
        FolderSize.analyze(&root, &scan).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    scan.clone().cancel();
    assert_eq!(
        FolderSize.analyze(&root, &scan).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

struct Remote(Option<Scan>);

impl FileSource for Remote {
    fn is_remote(&self) -> bool {
        true
    }

    fn is_link(&self, path: &Path) -> io::Result<bool> {
        assert!(path.starts_with("root"));
        Ok(path.ends_with("link"))
    }

    fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
        panic!("scans must use metadata from the tree listing")
    }

    fn list_tree(&self, path: &Path) -> io::Result<Vec<Entry>> {
        if path.ends_with("denied") {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        assert_eq!(path, Path::new("root"));
        if let Some(scan) = &self.0 {
            scan.cancel();
        }
        let entry = |name, kind, size| Entry::posix(path.join(name), kind, size);
        Ok(vec![
            entry("readable", Kind::File, Some(41)),
            entry("link", Kind::Other, None),
            entry("denied", Kind::Folder, None),
            entry("unknown", Kind::File, None),
            entry("../outside", Kind::Folder, None),
            entry("..", Kind::Folder, None),
        ])
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        panic!("size analysis must not download content")
    }
}

#[test]
fn remote_paths_stay_on_the_source_and_omissions_are_explicit() {
    let root = Location {
        source: Arc::new(Remote(None)),
        path: "root".into(),
    };
    let scan = Scan::default();
    let command = command::SizeCommand("must-not-run".into());
    let report = command.analyze(&root, &scan).unwrap();
    let map = command.breakdown(&root, &Scan::default()).unwrap();
    assert_eq!(map.progress, report.progress);
    assert_eq!(map.sizes.len(), 1);
    assert_eq!(map.sizes[std::ffi::OsStr::new("readable")], 41);
    assert_eq!(
        snapshot(&map),
        vec![
            ("".into(), Kind::Folder, 41, false),
            ("readable".into(), Kind::File, 41, true),
        ]
    );
    assert_eq!(
        report.progress,
        Progress {
            bytes: 41,
            files: 1,
            folders: 1,
            skipped: 4
        }
    );
    assert_eq!(report.progress, scan.progress());
    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.path.ends_with("denied")
                && issue.error.kind() == io::ErrorKind::PermissionDenied)
    );
    assert!(
        !report
            .issues
            .iter()
            .any(|issue| issue.path.ends_with("link"))
    );
}

#[test]
fn cancellation_during_listing_discards_the_response() {
    let scan = Scan::default();
    let root = Location {
        source: Arc::new(Remote(Some(scan.clone()))),
        path: "root".into(),
    };
    assert_eq!(
        FolderSize.analyze(&root, &scan).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
    assert_eq!(scan.progress(), Progress::default());
}

struct LiveTree {
    scan: Scan,
    cancel: bool,
}

impl FileSource for LiveTree {
    fn is_remote(&self) -> bool {
        true
    }

    fn is_link(&self, _: &Path) -> io::Result<bool> {
        Ok(false)
    }

    fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
        panic!("live progress must not request another listing")
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        panic!("live progress must not read file contents")
    }

    fn list_tree(&self, path: &Path) -> io::Result<Vec<Entry>> {
        let scan = &self.scan;
        if path == Path::new("root") {
            assert_eq!(scan.row_count(), 0);
            return Ok(vec![
                Entry::posix(path.join("file"), Kind::File, Some(11)),
                Entry::posix(path.join("empty"), Kind::Folder, None),
                Entry::posix(path.join("data"), Kind::Folder, None),
            ]);
        }
        assert_eq!(scan.row_count(), 3);
        assert!(scan.row(3).is_none());
        let data = scan.row(0).unwrap();
        let empty = scan.row(1).unwrap();
        let file = scan.row(2).unwrap();
        assert_eq!(data.name, "data");
        assert_eq!(empty.name, "empty");
        assert_eq!(file.name, "file");
        assert_eq!(file.kind, Kind::File);
        assert_eq!((file.bytes, file.status), (11, RowStatus::Complete));
        if path.ends_with("empty") {
            assert_eq!((data.bytes, data.status), (257, RowStatus::Partial));
            assert_eq!(empty.status, RowStatus::Running);
            return Ok(Vec::new());
        }
        assert_eq!(data.status, RowStatus::Running);
        assert_eq!(empty.status, RowStatus::Pending);
        if path.ends_with("denied") {
            assert_eq!(data.bytes, 257);
            if self.cancel {
                scan.cancel();
            }
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        assert!(path.ends_with("data"));
        assert_eq!(data.bytes, 0);
        let mut entries = vec![Entry::posix(path.join("denied"), Kind::Folder, None)];
        entries
            .extend((0..257).map(|i| Entry::posix(path.join(i.to_string()), Kind::File, Some(1))));
        Ok(entries)
    }
}

#[test]
fn live_rows_track_pending_partial_and_empty_folders_during_the_same_walk() {
    for cancel in [false, true] {
        let scan = Scan::default();
        let root = Location {
            source: Arc::new(LiveTree {
                scan: scan.clone(),
                cancel,
            }),
            path: "root".into(),
        };
        let result = Snapshots::default().scan(&root, &scan, true);
        let data = scan.row(0).unwrap();
        assert_eq!((data.bytes, data.status), (257, RowStatus::Partial));
        let empty = scan.row(1).unwrap();
        if cancel {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
            assert_eq!(empty.status, RowStatus::Pending);
        } else {
            assert_eq!((empty.bytes, empty.status), (0, RowStatus::Complete));
            let report = result.unwrap();
            assert_eq!(report.progress.bytes, 268);
            assert_eq!(report.progress, scan.progress());
            assert_eq!(report.sizes[&data.name], data.bytes);
        }
    }
}

#[test]
fn live_rows_include_the_reused_branch_once() {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let child = root.at(root.path.join("cache"));
    fs::create_dir(&child.path).unwrap();
    fs::write(child.path.join("file"), [0; 31]).unwrap();
    let mut snapshots = Snapshots::default();
    let cached = FolderSize.breakdown(&child, &Scan::default()).unwrap();
    snapshots.insert(child.clone(), Arc::new(cached));
    fs::write(child.path.join("file"), [0; 62]).unwrap();
    let scan = Scan::default();
    let report = snapshots.scan(&root, &scan, true).unwrap();
    assert_eq!(scan.row_count(), 1);
    let row = scan.row(0).unwrap();
    assert_eq!(row.name, "cache");
    assert_eq!((row.bytes, row.status), (31, RowStatus::Complete));
    assert_eq!(report.progress.bytes, row.bytes);
}

#[test]
fn deep_snapshot_lists_each_folder_once_and_keeps_all_small_files() {
    use std::sync::atomic::AtomicUsize;

    struct DeepTree(AtomicUsize);
    impl FileSource for DeepTree {
        fn is_link(&self, _: &Path) -> io::Result<bool> {
            Ok(false)
        }

        fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
            panic!("must use tree metadata")
        }

        fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            if folder.components().count() < 512 {
                return Ok(vec![Entry::posix(folder.join("d"), Kind::Folder, None)]);
            }
            Ok((0..4000)
                .map(|i| Entry::posix(folder.join(i.to_string()), Kind::File, Some(1)))
                .collect())
        }

        fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
            panic!("must not read any file")
        }
    }

    let source = Arc::new(DeepTree(AtomicUsize::new(0)));
    let location = Location {
        source: source.clone(),
        path: "root".into(),
    };
    let report = FolderSize.breakdown(&location, &Scan::default()).unwrap();
    assert_eq!(report.progress.bytes, 4000);
    assert_eq!(report.nodes.len(), 4512);
    assert_eq!(report.nodes[0].bytes, 4000);
    assert_eq!(report.relative_path(512).components().count(), 512);
    assert_eq!(source.0.load(Ordering::Relaxed), 512);
}

#[cfg(unix)]
#[test]
fn cached_folder_replaced_by_its_own_child_is_rescanned() {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().join("root"),
    };
    let data = root.at(root.path.join("Data"));
    fs::create_dir_all(data.path.join("child")).unwrap();
    fs::write(data.path.join("original"), b"abc").unwrap();
    fs::write(data.path.join("child/file"), b"d").unwrap();
    let mut snapshots = Snapshots::default();
    let branch = FolderSize.breakdown(&data, &Scan::default()).unwrap();
    snapshots.insert(data.clone(), Arc::new(branch));

    let saved = temp.path().join("saved");
    fs::rename(&data.path, &saved).unwrap();
    fs::rename(saved.join("child"), &data.path).unwrap();
    let report = snapshots.scan(&root, &Scan::default(), true).unwrap();
    assert_eq!(report.progress.bytes, 1);
    assert_eq!(report.progress.files, 1);
    assert_eq!(report.progress.folders, 2);
}

#[cfg(unix)]
#[test]
fn local_directory_aliases_and_overlapping_cached_branches() {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let data = root.at(root.path.join("Data"));
    let users = data.path.join("Users");
    let other = root.path.join("Other/Users");
    fs::create_dir_all(&users).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(users.join("file"), b"abc").unwrap();
    fs::hard_link(users.join("file"), other.join("file")).unwrap();
    fs::write(data.path.join("only here"), b"d").unwrap();
    let branch = FolderSize.breakdown(&data, &Scan::default()).unwrap();
    let mut cached = HashMap::from([(data.path.as_path(), &branch)]);
    let mut report = Report::default();
    assert!(
        report
            .directories
            .visit_directory(&users, &mut cached)
            .unwrap()
            .is_some()
    );
    assert!(
        report
            .directories
            .visit_directory(&users.join("../Users"), &mut cached)
            .unwrap()
            .is_none()
    );
    assert!(
        report
            .directories
            .visit_directory(&other, &mut cached)
            .unwrap()
            .is_some()
    );
    assert!(
        report
            .directories
            .visit_directory(&data.path, &mut cached)
            .unwrap()
            .is_some()
    );
    assert!(
        cached.is_empty(),
        "a partial overlap must trigger a fresh listing"
    );

    let mut cached = HashMap::from([(data.path.as_path(), &branch)]);
    let mut report = Report::default();
    assert!(
        report
            .directories
            .visit_directory(&data.path, &mut cached)
            .unwrap()
            .is_some()
    );
    assert!(!cached.is_empty());
    assert!(
        report
            .directories
            .visit_directory(&users, &mut cached)
            .unwrap()
            .is_none()
    );

    // Both names of a hard-linked file contribute to the logical size.
    let totals = FolderSize
        .analyze(&root, &Scan::default())
        .unwrap()
        .progress;
    assert_eq!((totals.bytes, totals.files, totals.folders), (7, 3, 5));
    for threads in [1, 4] {
        let scan = Scan::with_threads(threads);
        assert_eq!(FolderSize.breakdown(&root, &scan).unwrap().progress, totals);
        assert_eq!(scan.progress(), totals);
    }
}

#[cfg(unix)]
#[test]
fn directory_cycles_and_file_links_are_excluded() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    fs::write(root.path.join("file"), b"abc").unwrap();
    symlink("file", root.path.join("link")).unwrap();
    symlink(".", root.path.join("cycle")).unwrap();
    let report = FolderSize.analyze(&root, &Scan::default()).unwrap();
    assert_eq!(
        report.progress,
        Progress {
            bytes: 3,
            files: 1,
            folders: 1,
            skipped: 0
        }
    );
    let map = FolderSize.breakdown(&root, &Scan::default()).unwrap();
    assert_eq!(map.nodes.len(), 2);
    assert!(map.nodes[0].complete);
}
