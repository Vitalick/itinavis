//! Validate a whole folder before moving anything. Every move, including
//! recovery, must refuse an existing destination.
use super::local::{Native, RenamePlatform};
use itinavis_files::{Entry, FileSource, Kind, Location, Publication, child_path};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ffi::OsStr,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

fn name(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}

fn key(name: &str, fold: bool) -> Cow<'_, str> {
    if fold {
        Cow::Owned(name.to_lowercase())
    } else {
        Cow::Borrowed(name)
    }
}

fn fold_case(folder: &Location) -> bool {
    Native::FOLD_CASE && !folder.source.is_remote()
}

fn valid(folder: &Location, value: &str) -> bool {
    let length = if folder.source.is_remote() {
        value.len()
    } else {
        Native::name_length(value)
    };
    length <= 255
        && !value.contains(['/', '\\'])
        && child_path(&folder.path, OsStr::new(value)).is_ok()
}

fn unchanged(before: &Entry, now: &Entry) -> bool {
    // The pane can populate a folder's size from an independent recursive scan.
    before.kind == now.kind
        && (before.kind == Kind::Folder || before.size == now.size)
        && before.metadata == now.metadata
}

/// Preview using the pane's unfiltered listing. Even child() can involve IPC.
pub(super) fn check(
    folder: &Location,
    entries: &[Entry],
    names: &[String],
    listing: &[Entry],
) -> Vec<Option<&'static str>> {
    if folder.source.publication() != Publication::Staged {
        return vec![Some("batch.error.unsupported"); entries.len()];
    }
    if names.len() != entries.len() {
        return vec![Some("batch.error.bad_name"); entries.len()];
    }
    let fold = fold_case(folder);
    let mut errors = vec![None; entries.len()];
    let mut selected = HashMap::with_capacity(entries.len());
    let mut targets = HashMap::with_capacity(names.len());
    for (i, (entry, target)) in entries.iter().zip(names).enumerate() {
        if entry.path.parent() != Some(&folder.path) {
            errors[i] = Some("batch.error.nested");
        } else if entry.kind == Kind::Other || !name(&entry.path).is_some_and(|s| valid(folder, s))
        {
            errors[i] = Some("batch.error.unsupported");
        } else if !valid(folder, target) {
            errors[i] = Some("batch.error.bad_name");
        } else if let Some(other) = selected.insert(&entry.path, i) {
            errors[i] = Some("batch.error.duplicate");
            errors[other] = Some("batch.error.duplicate");
        } else if let Some(other) = targets.insert(key(target, fold), i) {
            errors[i] = Some("batch.error.duplicate");
            errors[other] = Some("batch.error.duplicate");
        }
    }
    for current in listing {
        if let Some(i) = selected.remove(&current.path) {
            if !unchanged(&entries[i], current) {
                errors[i] = Some("batch.error.changed");
            }
        } else if let Some(file) = name(&current.path)
            && let Some(&i) = targets.get(&key(file, fold))
        {
            errors[i].get_or_insert("batch.error.occupied");
        }
    }
    for i in selected.into_values() {
        errors[i] = Some("batch.error.changed");
    }
    errors
}

fn problem(key: &str, path: &Path) -> io::Error {
    let kind = match key {
        "batch.error.occupied" | "batch.error.duplicate" => ErrorKind::AlreadyExists,
        "batch.error.unsupported" => ErrorKind::Unsupported,
        "batch.error.changed" => ErrorKind::InvalidData,
        _ => ErrorKind::InvalidInput,
    };
    io::Error::new(kind, format!("{key} · {}", path.display()))
}

struct Change<'a> {
    entry: &'a Entry,
    identity: Option<u128>,
    temporary: Option<PathBuf>,
    target: &'a Path,
}

impl Change<'_> {
    fn move_new(&self, source: &dyn FileSource, from: &Path, to: &Path) -> io::Result<()> {
        // Check the identity again before using a staged or published name.
        // SFTP has no stable inode ID, so compare its no-follow attributes.
        let matches = match self.identity {
            Some(id) => source.transfer_id(from)? == Some(id),
            None => source
                .transfer_info(from)?
                .is_some_and(|now| unchanged(self.entry, &now)),
        };
        if !matches {
            return Err(problem("batch.error.changed", from));
        }
        source.rename_new(from, to).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("{} → {} · {error}", from.display(), to.display()),
            )
        })
    }
}

#[derive(Debug)]
pub(super) struct Outcome {
    pub(super) entries: Vec<Entry>,
    pub(super) identities: Vec<Option<u128>>,
}

/// Return a new snapshot in selection order, suitable for a later undo.
pub(super) fn run(
    folder: &Location,
    entries: &[Entry],
    names: &[String],
    expected: Option<&[Option<u128>]>,
) -> io::Result<Outcome> {
    let source = folder.source.as_ref();
    if source.publication() != Publication::Staged {
        return Err(problem("batch.error.unsupported", &folder.path));
    }
    if entries.len() != names.len() || expected.is_some_and(|ids| ids.len() != entries.len()) {
        return Err(problem("batch.error.bad_name", &folder.path));
    }
    let listing = source.list(&folder.path)?;
    for (entry, error) in entries.iter().zip(check(folder, entries, names, &listing)) {
        if let Some(key) = error {
            return Err(problem(key, &entry.path));
        }
    }
    drop(listing);

    let fold = fold_case(folder);
    let originals: HashSet<_> = entries
        .iter()
        .filter_map(|e| name(&e.path).map(|s| key(s, fold)))
        .collect();
    let targets: Vec<_> = names.iter().map(|s| folder.path.join(s)).collect();
    let mut changes = Vec::with_capacity(entries.len());
    let mut identities = vec![None; entries.len()];
    for (i, ((entry, target), new_name)) in entries.iter().zip(&targets).zip(names).enumerate() {
        if &entry.path == target {
            continue;
        }
        // Only a destination borrowed from this selection needs two moves.
        // This includes cycles and case-only changes on case-insensitive disks.
        let temporary = originals.contains(&key(new_name, fold)).then(|| {
            folder
                .path
                .join(format!(".itinavis-{:032x}.tmp", rand::random::<u128>()))
        });
        if !source.is_remote() {
            identities[i] = source.transfer_id(&entry.path)?;
        }
        if expected.is_some_and(|ids| ids[i] != identities[i]) {
            return Err(problem("batch.error.changed", &entry.path));
        }
        changes.push(Change {
            entry,
            identity: identities[i],
            temporary,
            target,
        });
    }

    let mut journal = Vec::with_capacity(changes.len());
    let result = (|| {
        for change in &changes {
            let from = change.entry.path.as_path();
            let to = change.temporary.as_deref().unwrap_or(change.target);
            change.move_new(source, from, to)?;
            journal.push((change, from, to));
        }
        for change in &changes {
            if let Some(from) = change.temporary.as_deref() {
                change.move_new(source, from, change.target)?;
                journal.push((change, from, change.target));
            }
        }
        let listing = source.list(&folder.path)?;
        let fresh: HashMap<_, _> = listing.iter().map(|e| (&e.path, e)).collect();
        // Do not hand undo a snapshot of somebody else's replacement.
        for change in &changes {
            if let Some(id) = change.identity
                && source.transfer_id(change.target)? != Some(id)
            {
                return Err(problem("batch.error.changed", change.target));
            }
        }
        let entries = targets
            .iter()
            .zip(entries)
            .map(|(path, original)| {
                fresh
                    .get(path)
                    .filter(|item| !source.is_remote() || unchanged(original, item))
                    .copied()
                    .cloned()
                    .ok_or_else(|| problem("batch.error.changed", path))
            })
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Outcome {
            entries,
            identities,
        })
    })();

    result.map_err(|error| {
        // If a reverse move fails, its intermediate name might now be owned
        // by someone else. Never use that name as a rollback source.
        let mut failed = HashSet::new();
        let mut details = String::new();
        for (change, from, to) in journal.into_iter().rev() {
            if !failed.contains(&change.entry.path)
                && let Err(restore) = change.move_new(source, to, from)
            {
                failed.insert(&change.entry.path);
                details.push_str(&format!(
                    " · {} → {} · {restore}",
                    to.display(),
                    change.entry.path.display()
                ));
            }
        }
        if failed.is_empty() {
            error
        } else {
            io::Error::other(format!("batch.error.rollback_failed · {error}{details}"))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use itinavis_files::LocalFiles;
    use std::{
        fs,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    fn run(folder: &Location, entries: &[Entry], names: &[String]) -> io::Result<Vec<Entry>> {
        super::run(folder, entries, names, None).map(|result| result.entries)
    }

    fn setup() -> (tempfile::TempDir, Location, Vec<Entry>) {
        let dir = tempfile::tempdir().unwrap();
        let folder = Location {
            path: dir.path().to_owned(),
            source: Arc::new(LocalFiles),
        };
        fs::write(dir.path().join("a"), "first").unwrap();
        fs::write(dir.path().join("b"), "second").unwrap();
        let entries = LocalFiles.list(dir.path()).unwrap();
        (dir, folder, entries)
    }

    #[test]
    fn rejects_duplicates_occupied_targets_and_paths() {
        let (_dir, folder, entries) = setup();
        let check_one = |target: &str| check(&folder, &entries[..1], &[target.into()], &entries)[0];
        for invalid in ["", ".", "..", "x/y", r"..\other", "/outside", "bad\0name"] {
            assert_eq!(check_one(invalid), Some("batch.error.bad_name"));
        }
        #[cfg(windows)]
        for invalid in ["aux.txt", "a:stream", "foo.", "foo "] {
            assert_eq!(check_one(invalid), Some("batch.error.bad_name"));
        }
        assert_eq!(check_one("b"), Some("batch.error.occupied"));
        assert_eq!(
            check(&folder, &entries, &["b".into(), "b".into()], &entries),
            [Some("batch.error.duplicate"); 2]
        );
        let mut nested = entries[0].clone();
        nested.path.push("file");
        assert_eq!(
            check(&folder, &[nested], &["new".into()], &entries),
            [Some("batch.error.nested")]
        );
    }

    #[test]
    fn rotates_files_and_a_folder_then_undoes_in_selection_order() {
        let (dir, folder, _) = setup();
        let root = dir.path();
        fs::create_dir(root.join("c")).unwrap();
        fs::write(root.join("c/child"), "nested").unwrap();
        let mut entries = LocalFiles.list(root).unwrap();
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        entries[2].size = Some(6);
        let renamed = run(&folder, &entries, &["b".into(), "c".into(), "a".into()]).unwrap();
        assert_eq!(renamed[0].path, root.join("b"));
        assert_eq!(renamed[1].path, root.join("c"));
        assert_eq!(renamed[2].kind, Kind::Folder);
        assert_eq!(renamed[2].size, None);
        assert_eq!(fs::read_to_string(root.join("a/child")).unwrap(), "nested");
        run(&folder, &renamed, &["a".into(), "b".into(), "c".into()]).unwrap();
        assert_eq!(fs::read_to_string(root.join("a")).unwrap(), "first");
        assert_eq!(fs::read_to_string(root.join("b")).unwrap(), "second");
        assert_eq!(fs::read_to_string(root.join("c/child")).unwrap(), "nested");
        assert_eq!(fs::read_dir(root).unwrap().count(), 3);
    }

    #[test]
    fn case_only_change_keeps_untouched_entries_and_detects_stale_undo() {
        let (dir, folder, entries) = setup();
        let renamed = run(&folder, &entries, &["A".into(), "b".into()]).unwrap();
        assert_eq!(name(&renamed[0].path), Some("A"));
        fs::write(dir.path().join("A"), "edited after rename").unwrap();
        let err = run(&folder, &renamed, &["a".into(), "c".into()]).unwrap_err();
        assert!(err.to_string().starts_with("batch.error.changed"));
        assert!(dir.path().join("b").exists());
    }

    #[test]
    fn undo_checks_identity_even_when_the_entry_metadata_matches() {
        let (dir, folder, entries) = setup();
        let mut result = super::run(&folder, &entries, &["x".into(), "y".into()], None).unwrap();
        // Simulate a replacement with an identical metadata snapshot.
        fs::rename(dir.path().join("y"), dir.path().join("saved")).unwrap();
        fs::write(dir.path().join("y"), "other").unwrap();
        result.entries[1] = LocalFiles
            .list(dir.path())
            .unwrap()
            .into_iter()
            .find(|e| name(&e.path) == Some("y"))
            .unwrap();
        let err = super::run(
            &folder,
            &result.entries,
            &["a".into(), "b".into()],
            Some(&result.identities),
        )
        .unwrap_err();
        assert!(err.to_string().starts_with("batch.error.changed"));
        assert!(dir.path().join("x").exists());
        assert_eq!(fs::read_to_string(dir.path().join("y")).unwrap(), "other");
    }

    #[test]
    fn rechecks_occupied_targets_before_moving_the_first_item() {
        let (dir, folder, entries) = setup();
        let names = ["x".into(), "y".into()];
        assert_eq!(check(&folder, &entries, &names, &entries), [None; 2]);
        fs::write(dir.path().join("y"), "outside").unwrap();
        assert_eq!(
            run(&folder, &entries, &names).unwrap_err().kind(),
            ErrorKind::AlreadyExists
        );
        assert!(dir.path().join("a").exists());
        assert!(!dir.path().join("x").exists());
    }

    enum Race {
        ClaimTarget { block_restore: bool },
        FailSwap(AtomicBool),
    }

    impl FileSource for Race {
        fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
            LocalFiles.list(path)
        }
        fn open(&self, path: &Path) -> io::Result<Box<dyn io::Read + Send>> {
            LocalFiles.open(path)
        }
        fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
            LocalFiles.transfer_info(path)
        }
        fn is_remote(&self) -> bool {
            true
        }
        fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
            match self {
                Self::ClaimTarget { block_restore } if name(to) == Some("y") => {
                    fs::write(to, "outside")?;
                    if *block_restore {
                        fs::write(to.with_file_name("a"), "new owner")?;
                    }
                }
                Self::FailSwap(first)
                    if name(to) == Some("a") && first.swap(false, Ordering::Relaxed) =>
                {
                    return Err(ErrorKind::PermissionDenied.into());
                }
                _ => {}
            }
            LocalFiles.rename_new(from, to)
        }
    }

    #[test]
    fn failure_after_publishing_half_a_swap_restores_both_names() {
        let (dir, mut folder, entries) = setup();
        folder.source = Arc::new(Race::FailSwap(AtomicBool::new(true)));
        let err = run(&folder, &entries, &["b".into(), "a".into()]).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::PermissionDenied);
        assert_eq!(fs::read_to_string(dir.path().join("a")).unwrap(), "first");
        assert_eq!(fs::read_to_string(dir.path().join("b")).unwrap(), "second");
        // Windows can briefly list a second .tmp file beside a renamed file.
        // The originals must be readable immediately and no extra file may remain.
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
        loop {
            let files = LocalFiles.list(dir.path()).unwrap();
            let names = files.iter().map(|e| name(&e.path)).collect::<Vec<_>>();
            if names.len() <= 2 || std::time::Instant::now() >= deadline {
                assert_eq!(names, [Some("a"), Some("b")]);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn collision_recovers_without_overwriting_a_new_owner() {
        for block_restore in [false, true] {
            let (dir, mut folder, entries) = setup();
            folder.source = Arc::new(Race::ClaimTarget { block_restore });
            let err = run(&folder, &entries, &["x".into(), "y".into()]).unwrap_err();
            let read = |file| fs::read_to_string(dir.path().join(file)).unwrap();
            assert_eq!(read("y"), "outside");
            assert_eq!(read("b"), "second");
            if block_restore {
                assert!(err.to_string().starts_with("batch.error.rollback_failed"));
                assert_eq!(read("x"), "first");
                assert_eq!(read("a"), "new owner");
            } else {
                assert!(!dir.path().join("x").exists());
                assert_eq!(read("a"), "first");
            }
        }
    }
}
