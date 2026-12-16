use super::{
    Arc, Collision, CopyProgress, FileSource, Kind, LocalFiles, LocalJournal, Location, Manifest,
    Options, PartialCopy, Path, TaskAction, Ticket, Transfer, fs,
};

fn setup(root: &Path) -> Transfer {
    let source = root.join("from");
    let target = root.join("to");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(source.join("a"), b"complete").unwrap();
    fs::write(source.join("b"), b"partial data").unwrap();
    fs::write(source.join("c"), b"not yet started").unwrap();
    let location = |path| Location {
        path,
        source: Arc::new(LocalFiles),
    };
    let items = LocalFiles.list(&source).unwrap();
    let manifest = Manifest::scan(location(source), items, &CopyProgress::default()).unwrap();
    Transfer {
        manifest: Arc::new(manifest),
        target: Some(location(target)),
        action: TaskAction::Copy,
        queued: false,
        options: Options::default(),
    }
}

fn save_partial(root: &Path, ticket: &Ticket, data: &[u8]) -> PartialCopy {
    let stage = root.join("to/.itinavis-a-b-c.part");
    fs::write(&stage, data).unwrap();
    let piece = PartialCopy {
        identity: LocalFiles.transfer_id(&stage).unwrap().unwrap(),
        stage,
        confirmed: 2,
    };
    ticket
        .record(&root.join("from/b"), &root.join("to/b"), &piece)
        .unwrap();
    piece
}

#[test]
fn recovery_rejects_parent_components_and_control_characters() {
    let temp = crate::tests::unlinked_tempdir();
    assert!(!super::local(&temp.path().join("../outside")));
    assert!(!super::local(&temp.path().join("line\nbreak")));
}

#[test]
fn new_copy_releases_its_manifest_and_checkpoints_only_large_files() {
    let temp = crate::tests::unlinked_tempdir();
    let root = temp.path();
    let queue = root.join("queue");
    let mut work = setup(root);
    let source = work.manifest.source.clone();
    let data = vec![7u8; 9 * 1024 * 1024 + 1];
    fs::write(root.join("from/b"), &data).unwrap();
    let items = LocalFiles.list(&source.path).unwrap();
    work.manifest = Arc::new(Manifest::scan(source, items, &CopyProgress::default()).unwrap());
    work.options.collision = Collision::Fail;
    let ticket = Arc::new(Ticket::create(&queue, &work).unwrap());
    let progress = CopyProgress::default();
    progress.track_local_copy(ticket.clone()).unwrap();
    work.manifest
        .execute(work.action, work.target.as_ref(), &work.options, &progress)
        .unwrap();
    assert_eq!(Arc::strong_count(&ticket), 1);
    let piece: super::Piece = super::read(&ticket.dir.join("partial.json")).unwrap();
    assert_eq!(piece.target, root.join("to/b"));
    assert_eq!(piece.confirmed, 8 * 1024 * 1024);
    assert_eq!(fs::read(root.join("to/b")).unwrap(), data);
    assert!(!piece.stage.exists());
    ticket.forget().unwrap();
}

#[test]
fn journal_survives_restart_resumes_private_sibling_and_keeps_completed_files() {
    let temp = crate::tests::unlinked_tempdir();
    let root = temp.path();
    let dir = root.join("queue");
    let work = setup(root);
    let ticket = Ticket::create(&dir, &work).unwrap();
    let piece = save_partial(root, &ticket, b"partial");
    fs::write(root.join("to/a"), b"complete").unwrap();
    let completed = LocalFiles.transfer_id(&root.join("to/a")).unwrap();
    assert!(
        Ticket::scan(&dir).unwrap().0.is_empty(),
        "an active job must stay leased"
    );
    drop(ticket);

    let (mut tickets, invalid) = Ticket::scan(&dir).unwrap();
    assert_eq!(invalid, 0);
    let ticket = tickets.pop().unwrap();
    let mut resumed = ticket.resume().unwrap();
    assert!(resumed.options.collision == Collision::Ask);
    resumed.options.collision = Collision::Fail; // no prompts expected
    let progress = CopyProgress::default();
    progress.track_local_copy(ticket.clone()).unwrap();
    resumed
        .manifest
        .execute(
            resumed.action,
            resumed.target.as_ref(),
            &resumed.options,
            &progress,
        )
        .unwrap();
    assert_eq!(
        LocalFiles.transfer_id(&root.join("to/a")).unwrap(),
        completed
    );
    assert_eq!(
        LocalFiles.transfer_id(&root.join("to/b")).unwrap(),
        Some(piece.identity)
    );
    assert_eq!(fs::read(root.join("to/b")).unwrap(), b"partial data");
    assert_eq!(fs::read(root.join("to/c")).unwrap(), b"not yet started");
    assert_eq!(progress.completed(), (3, 0));
    assert_eq!(progress.bytes(), (35, Some(35)));
    assert!(!piece.stage.exists());
    ticket.forget().unwrap();
    assert!(Ticket::scan(&dir).unwrap().0.is_empty());
}

#[test]
fn changed_source_or_invalid_prefix_cannot_be_published_or_deleted_on_forget() {
    let temp = crate::tests::unlinked_tempdir();
    let root = temp.path();
    let dir = root.join("queue");
    let mut work = setup(root);
    work.action = TaskAction::Move;
    assert!(!Ticket::eligible(&work));
    work.action = TaskAction::Copy;
    let ticket = Arc::new(Ticket::create(&dir, &work).unwrap());
    let piece = save_partial(root, &ticket, b"incorrect");
    let mut resumed = ticket.resume().unwrap();
    resumed.options.collision = Collision::Fail;
    let progress = CopyProgress::default();
    progress.track_local_copy(ticket.clone()).unwrap();
    // Start with just the first file already transferred.
    fs::write(root.join("to/a"), b"complete").unwrap();
    assert!(
        resumed
            .manifest
            .execute(
                resumed.action,
                resumed.target.as_ref(),
                &resumed.options,
                &progress
            )
            .is_err()
    );
    assert!(!root.join("to/b").exists());
    fs::write(root.join("from/a"), b"changed content").unwrap();
    assert!(ticket.resume().is_err());
    ticket.forget().unwrap();
    assert_eq!(fs::read(&piece.stage).unwrap(), b"incorrect");
    assert_eq!(
        LocalFiles
            .transfer_info(&piece.stage)
            .unwrap()
            .unwrap()
            .kind,
        Kind::File
    );
}
