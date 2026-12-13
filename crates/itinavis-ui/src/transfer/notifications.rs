use super::{Entry, LocalFiles, Location, Status, Workspace, bind_keys, format_size, label};
use gpui_kit::{
    AnyWindowHandle, AppContext, Entity, TestAppContext, component::WindowExt, test::TestWindowExt,
};
use itinavis_files::FileSource;
use std::{
    fs,
    io::{self, Read},
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

async fn workspace(
    cx: &mut TestAppContext,
    folder: &Location,
) -> (AnyWindowHandle, Entity<Workspace>) {
    // The production transfer worker wakes the UI from a separate OS thread.
    cx.background_executor.allow_parking();
    let folder = folder.clone();
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    (window, workspace)
}

fn finish(cx: &mut TestAppContext, workspace: &Entity<Workspace>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    cx.run_until_parked();
    while cx.update(|cx| workspace.read(cx).transfers.busy()) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn partial_copy_replaces_its_start_and_details_reveals_the_job(cx: &mut TestAppContext) {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    fs::write(from.path().join("a"), b"a").unwrap();
    fs::write(from.path().join("b"), b"b").unwrap();
    fs::write(to.path().join("b"), b"keep").unwrap();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: from.path().into(),
    };
    let target = source.at(to.path().into());
    let items = source.source.list(&source.path).unwrap();
    let (window, workspace) = workspace(cx, &source).await;
    let started = cx
        .update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                w.notice = Some("command output".into());
                w.start_transfer(source, items, target, false, win, cx);
                assert_eq!(w.transfers.jobs[0].summary(), label("copy_started"));
            });
            win.render_frame(cx);
            win.notifications(cx)[0].entity_id()
        })
        .unwrap();
    finish(cx, &workspace);
    cx.background_executor
        .advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let notes = win.notifications(cx);
        assert_eq!(notes.len(), 1);
        assert_ne!(notes[0].entity_id(), started);
        let view = workspace.read(cx);
        assert!(view.focus.is_focused(win));
        assert_eq!(view.notice.as_deref(), Some("command output"));
        let job = &view.transfers.jobs[0];
        assert!(matches!(job.state, Status::Skipped(_)));
        assert_eq!(job.progress.completed(), (1, 0));
        assert!(job.summary().contains(&format!("{} 1 ", label("copied"))));
        assert!(!view.transfers.open);
        win.click(("transfer-details", 0usize), cx);
        let transfers = &workspace.read(cx).transfers;
        assert!(transfers.open);
        assert_eq!(transfers.selected, Some(0));
        win.click("clear", cx);
        assert!(workspace.read(cx).transfers.jobs.is_empty());
    })
    .unwrap();
    assert_eq!(fs::read(to.path().join("a")).unwrap(), b"a");
    assert_eq!(fs::read(to.path().join("b")).unwrap(), b"keep");
}

// Hold writes on the dedicated worker threads until the queue controls have been exercised.
struct GatedDestination(Mutex<mpsc::Receiver<()>>);
impl FileSource for GatedDestination {
    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        LocalFiles.list(folder)
    }
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        LocalFiles.open(path)
    }
    fn write_new(&self, path: &Path, reader: &mut dyn Read) -> io::Result<()> {
        self.0
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(10))
            .map_err(io::Error::other)?;
        LocalFiles.write_new(path, reader)
    }
}

#[gpui_kit::test]
async fn queued_parallel_and_cancelled_operations_each_have_one_notification(
    cx: &mut TestAppContext,
) {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c", "d"] {
        fs::write(from.path().join(name), b"abc").unwrap();
    }
    let (release, gate) = mpsc::channel();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: from.path().into(),
    };
    let target = Location {
        source: Arc::new(GatedDestination(Mutex::new(gate))),
        path: to.path().into(),
    };
    let (window, workspace) = workspace(cx, &source).await;
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            for item in source.source.list(&source.path).unwrap() {
                w.start_transfer(source.clone(), vec![item], target.clone(), false, win, cx);
            }
            let jobs = &w.transfers.jobs;
            assert!(jobs[0].running() && jobs[1].running());
            assert_eq!(jobs[2].summary(), label("queued"));
            assert_eq!(jobs[3].summary(), label("queued"));
        });
        win.render_frame(cx);
        let notes = win.notifications(cx);
        assert_eq!(notes.len(), 4);
        win.press("ctrl-j", cx);
        win.click(("pause", 1usize), cx);
        assert!(workspace.read(cx).transfers.jobs[1].progress.paused());
        win.click(("pause", 1usize), cx);
        assert!(!workspace.read(cx).transfers.jobs[1].progress.paused());
        assert_eq!(*notes, *win.notifications(cx));
        win.click(("cancel", 3usize), cx);
        assert!(matches!(
            workspace.read(cx).transfers.jobs[3].state,
            Status::Cancelled
        ));
        win.click(("cancel", 1usize), cx);
    })
    .unwrap();
    for _ in 0..3 {
        release.send(()).unwrap();
    }
    finish(cx, &workspace);
    cx.update_window(window, |_, win, cx| {
        assert_eq!(win.notifications(cx).len(), 4);
        let jobs = &workspace.read(cx).transfers.jobs;
        assert_eq!(jobs.len(), 4);
        for id in [0, 2] {
            assert!(matches!(jobs[id].state, Status::Done));
            assert!(jobs[id].summary().ends_with(&format_size(3, false)));
        }
        for id in [1, 3] {
            assert!(matches!(jobs[id].state, Status::Cancelled));
        }
    })
    .unwrap();
    assert!(!to.path().join("b").exists() && !to.path().join("d").exists());
}

#[gpui_kit::test]
async fn moves_and_deletions_share_the_log_without_erasing_command_output(cx: &mut TestAppContext) {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    fs::write(from.path().join("test"), b"data").unwrap();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: from.path().into(),
    };
    let target = source.at(to.path().into());
    let moved = source.source.list(&source.path).unwrap().pop().unwrap();
    let (window, workspace) = workspace(cx, &source).await;
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            w.notice = Some("output".into());
            w.confirmed_transfer(source.clone(), moved.clone(), Some(target.clone()), win, cx);
        });
    })
    .unwrap();
    finish(cx, &workspace);
    assert!(!moved.path.exists());
    let deleted = target.source.list(&target.path).unwrap().pop().unwrap();
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            w.confirmed_transfer(target, deleted, None, win, cx);
            w.confirmed_transfer(source, moved, None, win, cx);
        });
    })
    .unwrap();
    finish(cx, &workspace);
    assert!(!to.path().join("test").exists());
    cx.update_window(window, |_, win, cx| {
        let view = workspace.read(cx);
        let jobs = &view.transfers.jobs;
        assert_eq!(view.notice.as_deref(), Some("output"));
        assert!(jobs[0].summary().starts_with(&label("moved")));
        assert_eq!(jobs[1].summary(), label("deleted"));
        assert_eq!(jobs[2].summary(), label("delete_error"));
        assert_eq!(win.notifications(cx).len(), 3);
    })
    .unwrap();
}
