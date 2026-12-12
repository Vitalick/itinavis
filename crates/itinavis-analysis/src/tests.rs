use super::*;
use itinavis_files::{Entry, FileSource, LocalFiles};
use std::{fs, io::Read, path::Path};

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
    let full = FolderSize.breakdown(&root, &Scan::default()).unwrap();
    assert_eq!(full.progress, result.progress);
    assert_eq!(full.sizes.len(), 3);
    assert_eq!(full.sizes[std::ffi::OsStr::new("вложенная")], 257);
    assert_eq!(full.sizes[std::ffi::OsStr::new("zero")], 0);
}

#[test]
#[ignore = "set ITINAVIS_SIZE_ANALYZER to a trusted CLI supporting CSV export"]
fn external_scanner_matches_local_breakdown() {
    let program = std::env::var_os("ITINAVIS_SIZE_ANALYZER").unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    fs::create_dir_all(root.path.join("Каталог, с пробелами/empty")).unwrap();
    fs::write(root.path.join("Каталог, с пробелами/nested.dat"), [0; 2048]).unwrap();
    fs::write(root.path.join("notes.txt"), [0; 1024]).unwrap();
    let external = command::SizeCommand(program.into());
    let report = external.breakdown(&root, &Scan::default()).unwrap();
    let native = FolderSize.breakdown(&root, &Scan::default()).unwrap();
    assert_eq!(native.progress, report.progress);
    assert_eq!(report.progress.bytes, 3072);
    assert_eq!(native.sizes, report.sizes);
    assert_eq!(
        external.analyze(&root, &Scan::default()).unwrap().progress,
        native.progress
    );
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
        let entry = |name, kind, size| Entry {
            path: path.join(name),
            kind,
            size,
        };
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
}
