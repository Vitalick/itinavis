use super::*;
use crate::{FileSource, LocalFiles};
use std::{
    fs, thread,
    time::{Duration, Instant},
};

fn location(path: &Path) -> Location {
    Location {
        source: Arc::new(LocalFiles),
        path: path.into(),
    }
}

fn plan(source: &Location) -> Manifest {
    let items = source.source.list(&source.path).unwrap();
    Manifest::scan(source.clone(), items, &CopyProgress::default()).unwrap()
}

fn run(
    plan: &Manifest,
    action: Action,
    target: Option<&Location>,
    options: Options,
    mut respond: impl FnMut(&Question) -> Answer,
) -> (CopyProgress, io::Result<()>) {
    let progress = CopyProgress::default();
    let result = thread::scope(|scope| {
        let handle = scope.spawn(|| plan.execute(action, target, &options, &progress));
        struct Cancel<'a>(&'a CopyProgress);
        impl Drop for Cancel<'_> {
            fn drop(&mut self) {
                if thread::panicking() {
                    self.0.cancel();
                }
            }
        }
        let _guard = Cancel(&progress);
        let deadline = Instant::now() + Duration::from_secs(8);
        while !handle.is_finished() {
            assert!(Instant::now() < deadline, "operation did not finish");
            if let Some(q) = progress.question() {
                let answer = respond(&q);
                assert!(progress.answer(q.id, answer));
                assert!(!progress.answer(q.id, once(Decision::Cancel)));
            }
            thread::sleep(Duration::from_millis(2));
        }
        handle.join().unwrap()
    });
    (progress, result)
}

fn once(decision: Decision) -> Answer {
    Answer {
        decision,
        all: false,
    }
}

#[test]
fn current_file_progress_excludes_previous_files_in_the_batch() {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    fs::write(from.path().join("first"), [7; 8]).unwrap();
    fs::write(from.path().join("second"), [8; 12]).unwrap();
    let progress = CopyProgress::default();
    plan(&location(from.path()))
        .execute(
            Action::Copy,
            Some(&location(to.path())),
            &Options::default(),
            &progress,
        )
        .unwrap();
    let stats = progress.stats();
    let size = fs::metadata(&stats.current).unwrap().len();
    assert_eq!(progress.bytes(), (20, Some(20)));
    assert_eq!(stats.file_bytes(20), Some((size, Some(size))));
    assert_eq!(stats.file_bytes(20 - size + 2), Some((2, Some(size))));
    assert_eq!(stats.file_bytes(0), Some((0, Some(size))));
}

#[test]
fn resume_requires_a_matching_prefix_and_keeps_mismatches_untouched() {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    fs::write(from.path().join("object"), b"the exact bytes").unwrap();
    let path = to.path().join("object");
    let manifest = plan(&location(from.path()));
    let dest = location(to.path());
    for (prefix, valid) in [("the wrong", false), ("the ex", true)] {
        fs::write(&path, prefix).unwrap();
        let (progress, result) = run(
            &manifest,
            Action::Copy,
            Some(&dest),
            Options::default(),
            |q| {
                if q.issue == Issue::File {
                    assert!(q.allows(&Decision::Resume));
                    once(Decision::Resume)
                } else {
                    assert_eq!(q.issue, Issue::Failure(io::ErrorKind::InvalidData));
                    once(Decision::Skip)
                }
            },
        );
        result.unwrap();
        assert_eq!(progress.completed().0, u64::from(valid));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            if valid { "the exact bytes" } else { prefix }
        );
    }
}

// Simulate SFTP metadata without file IDs and an external change during stat.
// The worker observes the old response even if pause + resume both happened
// while the request was in flight.
struct Race {
    file: PathBuf,
    progress: Arc<CopyProgress>,
    calls: AtomicU64,
    replace_on: u64,
    pause: bool,
    replacement: &'static [u8],
}

impl FileSource for Race {
    fn is_remote(&self) -> bool {
        true
    }
    fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
        LocalFiles.list(path)
    }
    fn is_link(&self, path: &Path) -> io::Result<bool> {
        LocalFiles.is_link(path)
    }
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        LocalFiles.open(path)
    }
    fn write_new(&self, path: &Path, input: &mut dyn Read) -> io::Result<()> {
        LocalFiles.write_new(path, input)
    }
    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        LocalFiles.rename_new(from, to)
    }
    fn remove(&self, path: &Path, kind: Kind) -> io::Result<()> {
        LocalFiles.remove(path, kind)
    }
    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        let entry = LocalFiles.transfer_info(path)?;
        if self.file == path
            && entry.is_some()
            && self.calls.fetch_add(1, Relaxed) + 1 == self.replace_on
        {
            if self.pause {
                self.progress.set_paused(true);
            }
            fs::write(path, self.replacement)?;
            if self.pause {
                self.progress.set_paused(false);
            }
        }
        Ok(entry)
    }
}

#[test]
fn move_never_unlinks_the_source_after_a_same_length_swap_even_with_verify_off() {
    // First stat after publication, then last stat after comparing all bytes.
    for (replace_on, pause) in [(1, false), (2, true)] {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let source = a.path().join("file");
        let file = b.path().join("file");
        fs::write(&source, b"mine").unwrap();
        let progress = Arc::new(CopyProgress::default());
        let destination = Location {
            path: b.path().into(),
            source: Arc::new(Race {
                file: file.clone(),
                progress: progress.clone(),
                calls: AtomicU64::default(),
                replace_on,
                pause,
                replacement: b"swap",
            }),
        };
        let options = Options {
            collision: Collision::Fail,
            ..Default::default()
        };
        let err = plan(&location(a.path()))
            .execute(Action::Move, Some(&destination), &options, &progress)
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&source).unwrap(), b"mine");
        assert_eq!(fs::read(&file).unwrap(), b"swap");
        assert_eq!(progress.stats().kept, 1);
    }
}

#[test]
fn pause_during_the_last_source_stat_invalidates_a_pending_delete() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    fs::write(&file, b"mine").unwrap();
    let progress = Arc::new(CopyProgress::default());
    let source = Location {
        path: dir.path().into(),
        source: Arc::new(Race {
            file: file.clone(),
            progress: progress.clone(),
            calls: AtomicU64::default(),
            replace_on: 2,
            pause: true,
            replacement: b"other object",
        }),
    };
    let options = Options {
        collision: Collision::Fail,
        ..Default::default()
    };
    let err = plan(&source)
        .execute(Action::Delete, None, &options, &progress)
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(file).unwrap(), b"other object");
}

#[test]
fn alias_between_remote_and_local_mount_cannot_move_a_file_onto_itself() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("data");
    fs::write(&file, b"keep").unwrap();
    let source = Location {
        path: dir.path().into(),
        source: Arc::new(Faulty {
            fail_read: AtomicBool::new(false),
            fail_delete: AtomicBool::new(false),
        }),
    };
    let options = Options {
        name: Some(if cfg!(windows) {
            "DATA".into()
        } else {
            "data".into()
        }),
        preserve_attributes: true,
        preserve_time: true,
        ..Default::default()
    };
    let (progress, result) = run(
        &plan(&source),
        Action::Move,
        Some(&location(dir.path())),
        options,
        |q| {
            once(match q.issue {
                Issue::File => Decision::Replace,
                Issue::Failure(io::ErrorKind::InvalidInput) => Decision::Skip,
                _ => panic!("{q:?}"),
            })
        },
    );
    result.unwrap();
    assert_eq!(progress.stats().failed, 1);
    assert_eq!(fs::read(&file).unwrap(), b"keep");
    assert_only_file(dir.path(), &file);
}

#[test]
fn disappeared_conflict_cannot_turn_skip_into_a_move() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let source = a.path().join("file");
    let target = b.path().join("file");
    fs::write(&source, b"mine").unwrap();
    for decision in [Decision::Skip, Decision::Replace] {
        fs::write(&target, b"existing").unwrap();
        let mut asked = 0;
        let (_, result) = run(
            &plan(&location(a.path())),
            Action::Move,
            Some(&location(b.path())),
            Options::default(),
            |q| {
                asked += 1;
                match q.issue {
                    Issue::File => {
                        fs::remove_file(&target).unwrap();
                        once(decision.clone())
                    }
                    Issue::Failure(io::ErrorKind::NotFound) => once(Decision::Skip),
                    _ => panic!("{q:?}"),
                }
            },
        );
        result.unwrap();
        assert_eq!(asked, if decision == Decision::Skip { 1 } else { 2 });
        assert!(!target.exists());
        assert_eq!(fs::read(&source).unwrap(), b"mine");
    }
}

#[test]
fn replacing_the_target_directory_during_a_question_prevents_publication() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let old = b.path().join("old");
    let dest = b.path().join("chosen");
    fs::create_dir(&dest).unwrap();
    fs::write(a.path().join("file"), b"mine").unwrap();
    fs::write(dest.join("file"), b"existing").unwrap();
    let (progress, result) = run(
        &plan(&location(a.path())),
        Action::Move,
        Some(&location(&dest)),
        Options::default(),
        |q| match q.issue {
            Issue::File => {
                fs::rename(&dest, &old).unwrap();
                fs::create_dir(&dest).unwrap();
                once(Decision::Replace)
            }
            Issue::Failure(io::ErrorKind::InvalidData) => once(Decision::Skip),
            _ => panic!("{q:?}"),
        },
    );
    result.unwrap();
    assert_eq!(progress.stats().failed, 1);
    assert!(!dest.join("file").exists());
    assert_eq!(fs::read(old.join("file")).unwrap(), b"existing");
    assert_eq!(fs::read(a.path().join("file")).unwrap(), b"mine");
}

// On Windows a delete-pending name can still be returned by FindFirstFile
// while a background file indexer holds its last handle.
fn assert_only_file(folder: &Path, file: &Path) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let paths = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        if paths == [file] || Instant::now() >= deadline {
            assert_eq!(paths, [file]);
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn changed_target_requires_another_decision_and_all_is_scoped() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    for file in ["a.txt", "b.txt", "c.txt"] {
        fs::write(a.path().join(file), "source").unwrap();
        fs::write(b.path().join(file), "old").unwrap();
    }
    fs::write(a.path().join("d"), "file").unwrap();
    fs::create_dir(b.path().join("d")).unwrap();
    let manifest = plan(&location(a.path()));
    let target = location(b.path());
    let mut calls = 0;
    let (progress, result) = run(
        &manifest,
        Action::Copy,
        Some(&target),
        Options::default(),
        |q| {
            calls += 1;
            match calls {
                1 => {
                    assert_eq!(q.issue, Issue::File);
                    fs::write(b.path().join("a.txt"), "updated during prompt").unwrap();
                    once(Decision::Replace)
                }
                2 => {
                    assert_eq!(q.existing.as_ref().unwrap().size, Some(21));
                    Answer {
                        decision: Decision::KeepBoth,
                        all: true,
                    }
                }
                3 => {
                    assert_eq!(q.issue, Issue::DifferentKinds);
                    assert!(!q.allows(&Decision::Replace));
                    once(Decision::Rename("other".into()))
                }
                _ => panic!("unexpected question {q:?}"),
            }
        },
    );
    result.unwrap();
    assert_eq!(calls, 3);
    assert_eq!(progress.completed(), (4, 0));
    assert_eq!(
        fs::read(b.path().join("a.txt")).unwrap(),
        b"updated during prompt"
    );
    assert_eq!(fs::read(b.path().join("b (2).txt")).unwrap(), b"source");
    assert!(b.path().join("d").is_dir());
    assert_eq!(fs::read(b.path().join("other")).unwrap(), b"file");
    let (progress, result) = run(
        &manifest,
        Action::Copy,
        Some(&target),
        Options::default(),
        |_| once(Decision::Cancel),
    );
    assert!(result.is_err() && progress.cancelled());
    assert_eq!(progress.completed(), (0, 0));
}

#[test]
fn merged_move_only_removes_transferred_files_and_empty_planned_folders() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::create_dir_all(a.path().join("dir/sub")).unwrap();
    fs::create_dir_all(b.path().join("dir")).unwrap();
    for file in ["dir/sub/a.txt", "dir/skip.txt", "dir/b.tmp", "dir/c.bin"] {
        fs::write(a.path().join(file), "source").unwrap();
    }
    fs::write(b.path().join("dir/skip.txt"), "old").unwrap();
    fs::write(a.path().join("root.txt"), "source").unwrap();
    let manifest = plan(&location(a.path()));
    fs::write(a.path().join("dir/extra.txt"), "new").unwrap();
    let options = Options {
        include: "*.txt;*.tmp".into(),
        exclude: "b.*".into(),
        verify: true,
        ..Default::default()
    };
    let (progress, result) = run(
        &manifest,
        Action::Move,
        Some(&location(b.path())),
        options,
        |q| {
            once(match q.issue {
                Issue::Folder => Decision::Merge,
                Issue::File => Decision::Skip,
                _ => panic!("{q:?}"),
            })
        },
    );
    result.unwrap();
    assert!(progress.stats().skipped >= 3);
    assert!(!a.path().join("dir/sub").exists() && !a.path().join("root.txt").exists());
    for name in ["dir/sub/a.txt", "root.txt"] {
        assert_eq!(fs::read(b.path().join(name)).unwrap(), b"source");
    }
    for name in ["dir/skip.txt", "dir/b.tmp", "dir/c.bin", "dir/extra.txt"] {
        assert!(a.path().join(name).exists());
    }
    assert_eq!(fs::read(b.path().join("dir/skip.txt")).unwrap(), b"old");
    assert!(!b.path().join("dir/extra.txt").exists());
}

#[test]
fn delete_is_bound_to_the_confirmed_files_and_never_rescans_to_remove_new_entries() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("dir/nested")).unwrap();
    fs::write(root.path().join("dir/nested/old"), "delete").unwrap();
    fs::write(root.path().join("replace"), "a").unwrap();
    let manifest = plan(&location(root.path()));
    fs::write(root.path().join("replace"), "replacement").unwrap();
    fs::write(root.path().join("dir/new"), "new").unwrap();
    let (progress, result) = run(&manifest, Action::Delete, None, Options::default(), |q| {
        assert_eq!(q.issue, Issue::Failure(io::ErrorKind::InvalidData));
        once(Decision::Skip)
    });
    result.unwrap();
    assert_eq!(progress.completed(), (1, 1));
    assert_eq!(progress.stats().failed, 1);
    assert!(root.path().join("dir/new").exists());
    assert!(!root.path().join("dir/nested").exists());
    assert_eq!(
        fs::read(root.path().join("replace")).unwrap(),
        b"replacement"
    );
}

#[cfg(unix)]
#[test]
fn swapped_symlink_cannot_escape_a_confirmed_tree() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::create_dir(a.path().join("d")).unwrap();
    fs::write(a.path().join("d/file"), "keep").unwrap();
    let manifest = plan(&location(a.path()));
    fs::rename(a.path().join("d"), b.path().join("d")).unwrap();
    std::os::unix::fs::symlink(b.path().join("d"), a.path().join("d")).unwrap();
    let (_, result) = run(&manifest, Action::Delete, None, Options::default(), |_| {
        once(Decision::Skip)
    });
    result.unwrap();
    assert_eq!(fs::read(b.path().join("d/file")).unwrap(), b"keep");
}

struct Faulty {
    fail_read: AtomicBool,
    fail_delete: AtomicBool,
}
struct Broken;
impl Read for Broken {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::ConnectionReset.into())
    }
}
impl FileSource for Faulty {
    fn can_recycle(&self) -> bool {
        true
    }
    fn is_remote(&self) -> bool {
        true
    }
    fn is_link(&self, path: &Path) -> io::Result<bool> {
        LocalFiles.is_link(path)
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        LocalFiles.list(folder)
    }
    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        LocalFiles.transfer_info(path)
    }
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        if self.fail_read.swap(false, Relaxed) {
            return Ok(Box::new((&b"ab"[..]).chain(Broken)));
        }
        LocalFiles.open(path)
    }
    fn remove(&self, path: &Path, kind: Kind) -> io::Result<()> {
        if self.fail_delete.swap(false, Relaxed) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        LocalFiles.remove(path, kind)
    }
}

#[test]
fn unavailable_recycle_never_falls_back_to_remove() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("keep");
    fs::write(&file, "old").unwrap();
    let source = Location {
        source: Arc::new(Faulty {
            fail_read: AtomicBool::new(false),
            fail_delete: AtomicBool::new(false),
        }),
        path: dir.path().into(),
    };
    let (progress, result) = run(
        &plan(&source),
        Action::Recycle,
        None,
        Options::default(),
        |q| {
            assert_eq!(q.issue, Issue::Failure(io::ErrorKind::Unsupported));
            assert!(!q.allows(&Decision::Replace));
            once(Decision::Skip)
        },
    );
    result.unwrap();
    assert_eq!(progress.stats().failed, 1);
    assert_eq!(fs::read(file).unwrap(), b"old");
}

#[test]
fn read_only_is_not_silently_removed_or_overwritten() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let file = b.path().join("record");
    fs::write(a.path().join("record"), "new").unwrap();
    fs::write(&file, "old").unwrap();
    let mut permissions = fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).unwrap();
    let manifest = plan(&location(b.path()));
    assert!(manifest.protected);
    let respond = |q: &Question| match q.issue {
        Issue::File => once(Decision::Replace),
        Issue::Failure(io::ErrorKind::PermissionDenied) => once(Decision::Skip),
        _ => panic!("{q:?}"),
    };
    let (progress, result) = run(&manifest, Action::Delete, None, Options::default(), respond);
    result.unwrap();
    assert_eq!(progress.stats().failed, 1);
    let (progress, result) = run(
        &plan(&location(a.path())),
        Action::Copy,
        Some(&location(b.path())),
        Options::default(),
        respond,
    );
    result.unwrap();
    assert_eq!(progress.stats().failed, 1);
    assert!(fs::metadata(&file).unwrap().permissions().readonly());
    assert_eq!(fs::read(&file).unwrap(), b"old");
    assert_only_file(b.path(), &file);
}

#[test]
fn interrupted_replacement_keeps_old_data_and_move_retry_only_removes_verified_source() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let file = a.path().join("data");
    let dest = b.path().join("data");
    fs::write(&file, b"abcdef").unwrap();
    fs::write(&dest, b"old").unwrap();
    let source = Location {
        source: Arc::new(Faulty {
            fail_read: AtomicBool::new(true),
            fail_delete: AtomicBool::new(true),
        }),
        path: a.path().into(),
    };
    let mut seen = Vec::new();
    let (progress, result) = run(
        &plan(&source),
        Action::Move,
        Some(&location(b.path())),
        Options {
            verify: true,
            ..Default::default()
        },
        |q| {
            seen.push(q.issue);
            match q.issue {
                Issue::File => Answer {
                    decision: Decision::Replace,
                    all: true,
                },
                Issue::Failure(io::ErrorKind::ConnectionReset) => {
                    assert_eq!(fs::read(&dest).unwrap(), b"old");
                    assert_only_file(b.path(), &dest);
                    once(Decision::Retry)
                }
                Issue::RemoveAfterCopy(io::ErrorKind::PermissionDenied) => {
                    assert_eq!(fs::read(&dest).unwrap(), b"abcdef");
                    assert_eq!(fs::read(&file).unwrap(), b"abcdef");
                    once(Decision::Retry)
                }
                _ => panic!("{q:?}"),
            }
        },
    );
    result.unwrap();
    assert_eq!(seen.len(), 3);
    assert_eq!(progress.bytes(), (6, Some(6)));
    assert_eq!(progress.completed(), (1, 0));
    assert!(!file.exists());
    assert_eq!(fs::read(&dest).unwrap(), b"abcdef");
    assert_only_file(b.path(), &dest);
}
#[test]
fn same_length_and_timestamp_with_a_new_identity_is_not_the_confirmed_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("target");
    fs::write(&path, "old").unwrap();
    let source = location(dir.path());
    let manifest = plan(&source);
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    fs::rename(&path, dir.path().join("old")).unwrap();
    fs::File::create(&path).unwrap();
    fs::write(&path, "new").unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let (_, result) = run(&manifest, Action::Delete, None, Options::default(), |q| {
        assert_eq!(q.issue, Issue::Failure(io::ErrorKind::InvalidData));
        once(Decision::Skip)
    });
    result.unwrap();
    assert_eq!(fs::read(path).unwrap(), b"new");
}

#[test]
fn target_changed_while_staging_requires_a_fresh_choice_even_after_replace_all() {
    struct Swapped;
    impl FileSource for Swapped {
        fn transfer_id(&self, path: &Path) -> io::Result<Option<u128>> {
            LocalFiles.transfer_id(path)
        }
        fn is_link(&self, path: &Path) -> io::Result<bool> {
            LocalFiles.is_link(path)
        }
        fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
            LocalFiles.list(folder)
        }
        fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
            LocalFiles.transfer_info(path)
        }
        fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
            LocalFiles.open(path)
        }
        fn write_new(&self, path: &Path, input: &mut dyn Read) -> io::Result<()> {
            LocalFiles.write_new(path, input)?;
            let old = path.with_file_name("data");
            let modified = fs::metadata(&old)?.modified()?;
            fs::rename(&old, path.with_file_name("before"))?;
            fs::write(&old, "new")?;
            fs::OpenOptions::new()
                .write(true)
                .open(&old)?
                .set_modified(modified)
        }
        fn remove(&self, path: &Path, kind: Kind) -> io::Result<()> {
            LocalFiles.remove(path, kind)
        }
    }
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::write(a.path().join("data"), b"mine").unwrap();
    fs::write(b.path().join("data"), b"old").unwrap();
    let target = Location {
        source: Arc::new(Swapped),
        path: b.path().into(),
    };
    let mut asked = 0;
    let (progress, result) = run(
        &plan(&location(a.path())),
        Action::Copy,
        Some(&target),
        Options::default(),
        |q| {
            assert_eq!(q.issue, Issue::File);
            asked += 1;
            if asked == 1 {
                Answer {
                    decision: Decision::Replace,
                    all: true,
                }
            } else {
                once(Decision::Skip)
            }
        },
    );
    result.unwrap();
    assert_eq!(asked, 2);
    assert_eq!(progress.bytes().0, 0);
    assert_eq!(fs::read(b.path().join("data")).unwrap(), b"new");
    fs::remove_file(b.path().join("before")).unwrap();
    assert_only_file(b.path(), &b.path().join("data"));
}

#[test]
fn preserves_file_time_and_only_replaces_an_older_destination() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let file = a.path().join("record");
    let target = b.path().join("record");
    fs::write(&file, b"new").unwrap();
    fs::write(&target, b"old").unwrap();
    let set_time = |path: &Path, time: SystemTime| {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap()
    };
    set_time(&file, UNIX_EPOCH + Duration::from_secs(1700000050));
    set_time(&target, UNIX_EPOCH + Duration::from_secs(1700000000));
    let manifest = plan(&location(a.path()));
    let options = Options {
        verify: true,
        preserve_time: true,
        preserve_attributes: true,
        ..Default::default()
    };
    let (_, result) = run(
        &manifest,
        Action::Copy,
        Some(&location(b.path())),
        options.clone(),
        |q| {
            assert!(q.can_compare());
            once(Decision::Newer)
        },
    );
    result.unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"new");
    assert_eq!(
        fs::metadata(&file).unwrap().modified().unwrap(),
        fs::metadata(&target).unwrap().modified().unwrap()
    );
    fs::write(&target, b"current").unwrap();
    let (progress, result) = run(
        &manifest,
        Action::Copy,
        Some(&location(b.path())),
        options,
        |_| once(Decision::Newer),
    );
    result.unwrap();
    assert_eq!(progress.stats().skipped, 1);
    assert_eq!(fs::read(target).unwrap(), b"current");
}
