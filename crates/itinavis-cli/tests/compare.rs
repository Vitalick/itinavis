use itinavis_cli::{Change, Mode, Side, SyncOptions, compare};
use itinavis_files::{
    CopyProgress, Entry, FileSource, LocalFiles, Location,
    transfer::{Collision, Manifest, Options},
};
use std::{
    fs, io,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

fn local(path: &Path) -> Location {
    Location {
        source: Arc::new(LocalFiles),
        path: path.to_owned(),
    }
}
fn mirror() -> SyncOptions {
    SyncOptions {
        mode: Mode::Mirror,
        checksum: true,
        ..Default::default()
    }
}
fn roots() -> (tempfile::TempDir, Location, Location) {
    let temp = tempfile::tempdir().unwrap();
    let left = temp.path().join("l");
    let right = temp.path().join("r");
    fs::create_dir(&left).unwrap();
    fs::create_dir(&right).unwrap();
    (temp, local(&left), local(&right))
}

#[test]
fn mirror_checks_existing_content_and_removes_only_reviewed_items() -> io::Result<()> {
    let (_temp, left, right) = roots();
    fs::write(left.path.join("same"), b"new")?;
    fs::write(right.path.join("same"), b"old")?;
    fs::create_dir_all(left.path.join("новая/пустая"))?;
    fs::write(left.path.join("новая/zero"), b"")?;
    fs::create_dir_all(right.path.join("dir/sub"))?;
    fs::write(right.path.join("dir/sub/remove"), b"data")?;
    let p = CopyProgress::default();
    let preview = compare(left.clone(), right.clone(), mirror(), &p)?;
    assert_eq!(preview.rows().len(), 7);
    assert_eq!(preview.bytes(), 3);
    assert_eq!(fs::read(right.path.join("same"))?, b"old");
    assert_eq!(preview.apply(&p)?, 7);
    assert!(!right.path.join("dir").try_exists()?);
    assert_eq!(fs::read(right.path.join("same"))?, b"new");
    assert!(right.path.join("новая/пустая").is_dir());
    assert_eq!(fs::metadata(right.path.join("новая/zero"))?.len(), 0);
    assert!(compare(left, right, mirror(), &p)?.rows().is_empty());
    Ok(())
}

#[test]
fn stale_preview_and_cancel_prevent_all_writes() -> io::Result<()> {
    let (_temp, left, right) = roots();
    fs::write(left.path.join("a"), b"data")?;
    fs::write(right.path.join("b"), b"keep")?;
    let p = CopyProgress::default();
    let preview = compare(left.clone(), right.clone(), mirror(), &p)?;
    fs::write(right.path.join("b"), b"edit")?;
    assert!(preview.apply(&p).is_err());
    assert!(!right.path.join("a").try_exists()?);
    let next = compare(left, right.clone(), mirror(), &p)?;
    p.cancel();
    assert!(next.apply(&p).is_err());
    assert_eq!(fs::read(right.path.join("b"))?, b"edit");
    Ok(())
}

#[test]
fn filtered_and_deeper_children_keep_their_parent_alive() -> io::Result<()> {
    let (_temp, left, right) = roots();
    for folder in ["archive", "log/sub", "manual"] {
        fs::create_dir_all(right.path.join(folder))?
    }
    for path in [
        "archive/hidden.bak",
        "archive/remove.txt",
        "log/sub/file.txt",
        "manual/foo.txt",
    ] {
        fs::write(right.path.join(path), path)?;
    }
    let p = CopyProgress::default();
    let mut options = mirror();
    options.omit.insert("manual".into());
    options.exclude = "*.bak".into();
    options.depth = Some(2);
    let plan = compare(left, right.clone(), options, &p)?;
    assert_eq!(plan.rows().len(), 1);
    assert_eq!(plan.rows()[0].path, Path::new("archive/remove.txt"));
    plan.apply(&p)?;
    assert!(right.path.join("archive/hidden.bak").try_exists()?);
    assert!(right.path.join("log/sub/file.txt").try_exists()?);
    assert!(right.path.join("manual/foo.txt").try_exists()?);
    Ok(())
}

#[test]
fn ambiguous_edits_require_a_resolution_and_new_review() -> io::Result<()> {
    let (_temp, left, right) = roots();
    let now = SystemTime::now() - Duration::from_secs(60);
    for root in [&left, &right] {
        let path = root.path.join("name");
        fs::write(&path, root.path.to_string_lossy().as_bytes())?;
        fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(now)?;
    }
    fs::write(left.path.join("left"), b"one")?;
    fs::write(right.path.join("right"), b"two")?;
    let p = CopyProgress::default();
    let mut options = SyncOptions {
        mode: Mode::Both,
        checksum: true,
        ..Default::default()
    };
    let preview = compare(left.clone(), right.clone(), options.clone(), &p)?;
    assert!(preview.has_conflicts());
    assert!(preview.apply(&p).is_err());
    assert!(!right.path.join("left").try_exists()?);
    options.prefer.insert("name".into(), Side::Right);
    let resolved = compare(left.clone(), right.clone(), options, &p)?;
    assert_ne!(resolved.token(), preview.token());
    assert!(
        resolved
            .rows()
            .iter()
            .any(|r| r.action == Change::ReplaceLeft)
    );
    resolved.apply(&p)?;
    assert_eq!(
        fs::read(left.path.join("name"))?,
        fs::read(right.path.join("name"))?
    );
    assert_eq!(fs::read(left.path.join("right"))?, b"two");
    assert_eq!(fs::read(right.path.join("left"))?, b"one");
    Ok(())
}

#[test]
fn changing_the_approved_target_before_worker_start_is_rejected() -> io::Result<()> {
    let (_temp, left, right) = roots();
    fs::write(left.path.join("file"), b"a")?;
    let target = right.path.join("file");
    fs::write(&target, b"keep")?;
    let approved = right.source.transfer_info(&target)?.unwrap();
    let id = right.source.transfer_id(&target)?;
    let p = CopyProgress::default();
    let scan = Manifest::scan(left.clone(), left.source.list_tree(&left.path)?, &p)?;
    let options = Options {
        collision: Collision::Fail,
        ..Default::default()
    };
    fs::write(&target, b"newer")?;
    assert!(
        scan.replace_matching(&right, &approved, id, &options, &p)
            .is_err()
    );
    assert_eq!(fs::read(&target)?, b"newer");
    fs::remove_file(&target)?;
    assert!(
        scan.replace_matching(&right, &approved, id, &options, &p)
            .is_err()
    );
    assert!(!target.try_exists()?);
    Ok(())
}

#[test]
fn incomplete_source_never_produces_a_mirror_plan() -> io::Result<()> {
    struct Broken;
    impl FileSource for Broken {
        fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
        fn open(&self, _: &Path) -> io::Result<Box<dyn io::Read + Send>> {
            unreachable!()
        }
        fn is_link(&self, _: &Path) -> io::Result<bool> {
            Ok(false)
        }
        fn transfer_info(&self, p: &Path) -> io::Result<Option<Entry>> {
            LocalFiles.transfer_info(p)
        }
    }
    let (_temp, mut left, right) = roots();
    fs::write(right.path.join("file"), b"safe")?;
    let p = CopyProgress::default();
    assert!(compare(left.clone(), left.clone(), mirror(), &p).is_err());
    left.source = Arc::new(Broken);
    assert_eq!(
        compare(left, right.clone(), mirror(), &p)
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::PermissionDenied
    );
    assert_eq!(fs::read(right.path.join("file"))?, b"safe");
    Ok(())
}

#[test]
fn conditional_store_uses_publication_time_and_preserves_a_read_only_peer() -> io::Result<()> {
    use itinavis_files::{Kind, Publication};
    use std::{io::Read, sync::Mutex};
    #[derive(Default)]
    struct Store {
        bytes: Mutex<Option<Vec<u8>>>,
        read_only: bool,
    }
    impl FileSource for Store {
        fn publication(&self) -> Publication {
            if self.read_only {
                Publication::ReadOnly
            } else {
                Publication::Conditional
            }
        }
        fn is_remote(&self) -> bool {
            true
        }
        fn is_link(&self, _: &Path) -> io::Result<bool> {
            Ok(false)
        }
        fn list(&self, root: &Path) -> io::Result<Vec<Entry>> {
            Ok(self
                .bytes
                .lock()
                .unwrap()
                .iter()
                .map(|bytes| Entry::posix(root.join("file"), Kind::File, Some(bytes.len() as u64)))
                .collect())
        }
        fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
            let bytes = self
                .bytes
                .lock()
                .unwrap()
                .clone()
                .ok_or(io::ErrorKind::NotFound)?;
            Ok(Box::new(io::Cursor::new(bytes)))
        }
        fn transfer_id(&self, path: &Path) -> io::Result<Option<u128>> {
            Ok(self
                .bytes
                .lock()
                .unwrap()
                .as_ref()
                .filter(|_| path.ends_with("file"))
                .map(|bytes| bytes.len() as u128))
        }
        fn publish(&self, path: &Path, id: Option<u128>, input: &mut dyn Read) -> io::Result<()> {
            assert!(!self.read_only);
            assert_eq!(self.transfer_id(path)?, id);
            let mut bytes = Vec::new();
            input.read_to_end(&mut bytes)?;
            *self.bytes.lock().unwrap() = Some(bytes);
            Ok(())
        }
    }
    let (_temp, left, _) = roots();
    let right = Location {
        source: Arc::new(Store::default()),
        path: "/".into(),
    };
    for data in ["first", "second"] {
        fs::write(left.path.join("file"), data)?;
        let progress = CopyProgress::default();
        let plan = compare(left.clone(), right.clone(), mirror(), &progress)?;
        assert_eq!(plan.apply(&progress)?, 1);
        assert!(
            compare(left.clone(), right.clone(), mirror(), &progress)?
                .rows()
                .is_empty()
        );
    }
    let read_only = Location {
        source: Arc::new(Store {
            read_only: true,
            ..Default::default()
        }),
        path: "/".into(),
    };
    let progress = CopyProgress::default();
    let denied = compare(left, read_only, mirror(), &progress)?;
    assert!(denied.read_only_target());
    assert_eq!(
        denied.apply(&progress).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    Ok(())
}
