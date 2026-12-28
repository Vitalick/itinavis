#[cfg(any(windows, target_os = "linux"))]
mod attention;
mod drag;
mod exchange;
mod exit;
mod panes;

#[derive(Default)]
pub(super) struct OutgoingFiles(pub Vec<gpui_kit::FileDragPaths>);
impl gpui_kit::Global for OutgoingFiles {}

use super::{
    Collision, CopyProgress, Entry, LocalFiles, Location, Manifest, Options, Status, TaskAction,
    Transfer, Workspace, bind_keys, format_size, label,
};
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

#[test]
fn sounds_distinguish_sync_from_transfer_and_ignore_skips_and_cancellation() {
    let source: Arc<dyn FileSource> = Arc::new(LocalFiles);
    let mut transfers = super::Transfers::default();
    transfers.add_test_operation(&source, "a");
    let op = &mut transfers.jobs[0];
    let mut options = crate::settings::TransferSettings {
        sound: true,
        finish_notice: false,
        ..Default::default()
    };
    assert!(!op.completion_sound(&options));
    op.finish(Ok(()));
    assert!(op.completion_sound(&options));
    op.action = super::Action::Sync(String::new());
    assert!(!op.completion_sound(&options));
    options.sound_sync = true;
    assert!(op.completion_sound(&options));
    op.state = Status::Failed(String::new());
    assert!(!op.completion_sound(&options));
    options.sound_error = true;
    assert!(op.completion_sound(&options));
    op.state = Status::Skipped(String::new());
    assert!(!op.completion_sound(&options));
    op.state = Status::Cancelled;
    assert!(!op.completion_sound(&options));
}

pub(super) async fn workspace(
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

fn work(
    source: Location,
    items: Vec<Entry>,
    target: Option<Location>,
    action: TaskAction,
) -> Transfer {
    Transfer {
        manifest: Arc::new(Manifest::scan(source, items, &CopyProgress::default()).unwrap()),
        target,
        action,
        options: Options {
            collision: Collision::Fail,
            ..Default::default()
        },
        queued: false,
    }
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
async fn reviewed_sync_uses_the_transfer_queue_and_rejects_stale_jobs(cx: &mut TestAppContext) {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    fs::create_dir(from.path().join("folder")).unwrap();
    fs::write(from.path().join("folder/a"), b"one").unwrap();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: from.path().into(),
    };
    let target = source.at(to.path().into());
    let (window, workspace) = workspace(cx, &source).await;
    for stale in [true, false] {
        let plan = itinavis_cli::compare(
            source.clone(),
            target.clone(),
            Default::default(),
            &CopyProgress::default(),
        )
        .unwrap();
        if stale {
            fs::write(from.path().join("folder/a"), b"new bytes").unwrap();
        }
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| w.enqueue_sync(Arc::new(plan), win, cx));
            win.render_frame(cx);
        })
        .unwrap();
        finish(cx, &workspace);
        cx.update(|cx| {
            let transfers = &workspace.read(cx).transfers;
            let job = transfers.jobs.last().unwrap();
            if stale {
                assert!(matches!(job.state, Status::Failed(_)));
                assert!(!to.path().join("folder").exists());
            } else {
                assert!(matches!(job.state, Status::Done));
                assert_eq!(job.progress.completed(), (1, 1));
                assert_eq!(fs::read(to.path().join("folder/a")).unwrap(), b"new bytes");
            }
        });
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
                w.enqueue(work(source, items, Some(target), TaskAction::Copy), win, cx);
                assert_eq!(
                    w.transfers.jobs[0].summary(),
                    label("transfer.actions.copy_started")
                );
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
        assert!(
            job.summary()
                .contains(&format!("{} 1 ", label("transfer.actions.copied")))
        );
        assert!(!view.transfers.show_operations_panel);
        win.click(("transfer-details", 0usize), cx);
        let transfers = &workspace.read(cx).transfers;
        assert!(transfers.show_operations_panel);
        assert_eq!(transfers.selected, Some(0));
        win.render_frame(cx);
        assert!(win.find("tx-log-title").visible());
        win.press("escape", cx);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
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
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        LocalFiles.create_dir(path)
    }

    fn is_link(&self, path: &Path) -> io::Result<bool> {
        LocalFiles.is_link(path)
    }
    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        LocalFiles.rename_new(from, to)
    }
    fn remove(&self, path: &Path, kind: itinavis_files::Kind) -> io::Result<()> {
        LocalFiles.remove(path, kind)
    }
    fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
        LocalFiles.transfer_info(path)
    }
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
async fn nested_copy_shows_batch_and_current_file_before_opening_transfers(
    cx: &mut TestAppContext,
) {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    fs::create_dir(from.path().join("folder")).unwrap();
    for name in ["a", "b"] {
        fs::write(from.path().join("folder").join(name), b"abc").unwrap();
    }
    let source = Location {
        source: Arc::new(LocalFiles),
        path: from.path().into(),
    };
    let (release, gate) = mpsc::channel();
    let target = Location {
        source: Arc::new(GatedDestination(Mutex::new(gate))),
        path: to.path().into(),
    };
    let (window, workspace) = workspace(cx, &source).await;
    let items = source.source.list(&source.path).unwrap();
    release.send(()).unwrap();
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            w.settings.bars.top = true;
            w.enqueue(work(source, items, Some(target), TaskAction::Copy), win, cx)
        });
    })
    .unwrap();
    wait_for(cx, &workspace, |w| {
        let progress = &w.transfers.jobs[0].progress;
        progress.completed().0 == 1 && progress.stats().file_bytes(3) == Some((0, Some(3)))
    });
    cx.update_window(window, |_, win, cx| {
        let state = workspace.read(cx);
        assert!(!state.transfers.show_operations_panel);
        let progress = &state.transfers.jobs[0].progress;
        assert_eq!(progress.bytes(), (3, Some(6)));
        let name = progress.stats().current;
        win.render_frame(cx);
        let detail = win.find("tx-current-file");
        assert!(detail.visible());
        assert!(
            detail
                .label()
                .unwrap()
                .contains(&name.display().to_string())
        );
        assert!(detail.label().unwrap().contains("0%"));
        assert!(win.find("operations").label().unwrap().contains("50%"));
        win.press("ctrl-j", cx);
        win.render_frame(cx);
        assert!(win.find(("tx-current-path", 0usize)).visible());
    })
    .unwrap();
    release.send(()).unwrap();
    finish(cx, &workspace);
    cx.update(|cx| {
        let op = &workspace.read(cx).transfers.jobs[0];
        assert!(matches!(op.state, Status::Done));
        assert_eq!(op.progress.completed(), (2, 1));
    });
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
                w.enqueue(
                    work(
                        source.clone(),
                        vec![item],
                        Some(target.clone()),
                        TaskAction::Copy,
                    ),
                    win,
                    cx,
                );
            }
            let jobs = &w.transfers.jobs;
            assert!(jobs[0].running() && jobs[1].running());
            assert_eq!(jobs[2].summary(), label("status.queued"));
            assert_eq!(jobs[3].summary(), label("status.queued"));
        });
        win.render_frame(cx);
        let notes = win.notifications(cx);
        assert_eq!(notes.len(), 4);
        win.press("ctrl-j", cx);
        win.click(("transfer.queue.earlier", 3usize), cx);
        assert_eq!(workspace.read(cx).transfers.ordered()[0].id, 3);
        win.click(("transfer.queue.later", 3usize), cx);
        assert_eq!(workspace.read(cx).transfers.ordered()[0].id, 2);
        assert_eq!(*notes, *win.notifications(cx));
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
            assert!(
                jobs[id]
                    .summary()
                    .contains(&format!("{} 1", label("transfer.queue.pending")))
            );
        }
    })
    .unwrap();
    assert!(!to.path().join("b").exists() && !to.path().join("d").exists());
}

#[gpui_kit::test]
async fn queue_rate_dialog_persists_exact_values_and_zero_disables_it(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = workspace(cx, &folder).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("ctrl-j", cx);
    })
    .unwrap();
    for rate in [320u32, 0] {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("tx-rate-limit", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("tx-kib-per-second", cx);
            win.press("secondary-a", cx);
            win.input(&rate.to_string(), cx);
            win.click("ok", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(w.read(cx).settings.transfer.rate_kib, rate);
            assert_eq!(crate::Settings::read().transfer.rate_kib, rate);
        });
    }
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
    let stale = work(
        source.clone(),
        vec![moved.clone()],
        None,
        TaskAction::Delete,
    );
    let (window, workspace) = workspace(cx, &source).await;
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            w.notice = Some("output".into());
            w.enqueue(
                work(
                    source.clone(),
                    vec![moved.clone()],
                    Some(target.clone()),
                    TaskAction::Move,
                ),
                win,
                cx,
            );
        });
    })
    .unwrap();
    finish(cx, &workspace);
    assert!(!moved.path.exists());
    let deleted = target.source.list(&target.path).unwrap().pop().unwrap();
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| {
            w.enqueue(
                work(target, vec![deleted], None, TaskAction::Delete),
                win,
                cx,
            );
            w.enqueue(stale, win, cx);
        });
    })
    .unwrap();
    finish(cx, &workspace);
    assert!(!to.path().join("test").exists());
    cx.update_window(window, |_, win, cx| {
        let view = workspace.read(cx);
        let jobs = &view.transfers.jobs;
        assert_eq!(view.notice.as_deref(), Some("output"));
        assert!(
            jobs[0]
                .summary()
                .starts_with(&label("transfer.actions.moved"))
        );
        assert_eq!(jobs[1].summary(), label("transfer.actions.deleted"));
        assert_eq!(jobs[2].summary(), label("transfer.actions.delete_error"));
        assert_eq!(win.notifications(cx).len(), 3);
    })
    .unwrap();
}
pub(super) fn wait_for(
    cx: &mut TestAppContext,
    workspace: &Entity<Workspace>,
    ready: impl Fn(&Workspace) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        cx.run_until_parked();
        if cx.update(|cx| ready(workspace.read(cx))) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "job did not reach expected state"
        );
        std::thread::sleep(Duration::from_millis(5));
        cx.background_executor
            .advance_clock(Duration::from_millis(110));
    }
}

#[gpui_kit::test]
async fn conflict_survives_tab_change_frees_the_serial_queue_and_can_be_answered_or_cancelled(
    cx: &mut TestAppContext,
) {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    fs::write(from.path().join("a"), b"new").unwrap();
    fs::write(from.path().join("b"), b"second").unwrap();
    fs::write(to.path().join("a"), b"old").unwrap();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: from.path().into(),
    };
    let target = source.at(to.path().into());
    let (window, w) = workspace(cx, &source).await;
    let items = source.source.list(&source.path).unwrap();
    let enqueue = |cx: &mut TestAppContext, index: usize| {
        let mut transfer = work(
            source.clone(),
            vec![items[index].clone()],
            Some(target.clone()),
            TaskAction::Copy,
        );
        transfer.options.collision = Collision::Ask;
        transfer.queued = true;
        cx.update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                w.settings.serial = true;
                w.enqueue(transfer, win, cx);
            });
        })
        .unwrap();
    };
    enqueue(cx, 0);
    wait_for(cx, &w, |w| {
        w.transfers.jobs[0].progress.waiting() && w.transfers.selected == Some(0)
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(w.read(cx).transfers.show_operations_panel);
        win.press("ctrl-j", cx);
        win.press("ctrl-t", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_ne!(w.read(cx).active, 0);
        win.press("ctrl-shift-t", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let another = cx.update(|cx| w.read(cx).active);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.drag_to(("tab", 0usize), ("tab", another), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(w.read(cx).group(0), another);
        assert!(w.read(cx).transfers.jobs[0].progress.waiting());
    });
    enqueue(cx, 1);
    wait_for(cx, &w, |w| {
        w.transfers.jobs[0].progress.waiting() && matches!(w.transfers.jobs[1].state, Status::Done)
    });
    assert_eq!(fs::read(to.path().join("b")).unwrap(), b"second");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(w.read(cx).transfers.active_for(&source.source).len(), 1);
        win.press("ctrl-t", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_ne!(w.read(cx).active, 0);
        if !w.read(cx).transfers.show_operations_panel {
            win.press("ctrl-j", cx);
        }
        win.render_frame(cx);
        win.click(("decide", 0usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("transfer.conflict.replace").visible());
        win.click("transfer.conflict.replace", cx);
    })
    .unwrap();
    finish(cx, &w);
    assert_eq!(fs::read(to.path().join("a")).unwrap(), b"new");
    fs::write(to.path().join("a"), b"keep").unwrap();
    enqueue(cx, 0);
    wait_for(cx, &w, |w| {
        w.transfers.jobs[2].progress.waiting() && w.transfers.selected == Some(2)
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("cancel", 2usize), cx);
    })
    .unwrap();
    finish(cx, &w);
    cx.update(|cx| {
        let jobs = &w.read(cx).transfers;
        assert!(matches!(jobs.jobs[2].state, Status::Cancelled));
        assert!(jobs.active_for(&target.source).is_empty());
    });
    assert_eq!(fs::read(to.path().join("a")).unwrap(), b"keep");
}

#[gpui_kit::test]
async fn three_panes_skip_terminals_and_pick_a_destination_before_review(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = |name| {
        let path = temp.path().join(name);
        fs::create_dir(&path).unwrap();
        Location {
            path,
            source: Arc::new(LocalFiles),
        }
    };
    let left = folder("left");
    let source = folder("middle");
    let right = folder("right");
    fs::write(source.path.join("send.txt"), b"keep").unwrap();
    let (window, workspace) = workspace(cx, &left).await;
    let (middle_id, right_id) = cx
        .update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                w.solo = false;
                let middle = w.split_leaf(w.active, crate::SplitAxis::Columns);
                w.add_files(middle, source.clone(), win, cx);
                let last = w.split_leaf(middle, crate::SplitAxis::Columns);
                w.add_files(last, right.clone(), win, cx);
                w.activate(middle, cx);
                win.focus(&w.focus, cx);
                (middle, last)
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        workspace.update(cx, |w, cx| {
            w.update_pane(cx, |p, cx| p.step(1, cx));
            assert_eq!(w.active, middle_id);
            w.files.get_mut(&right_id).unwrap().terminal_tab = true;
            assert_eq!(w.destination(cx).unwrap().path, left.path);
            assert_eq!(w.transfer_direction(cx), Some("←"));
            w.confirm_move(win, cx);
            w.files.get_mut(&right_id).unwrap().terminal_tab = false;
        });
        win.render_frame(cx);
        assert_eq!(win.find("tx-path").value(), left.path.to_str());
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.press("f5", cx);
        win.render_frame(cx);
        assert!(win.find("transfer-target-picker").visible());
        assert!(win.find("transfer-target-highlight").visible());
        win.press("escape", cx);
        assert!(!win.has_active_dialog(cx));
        assert!(workspace.read(cx).transfers.highlight.is_none());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.press("f5", cx);
        win.render_frame(cx);
        win.press("left", cx);
        assert_eq!(workspace.read(cx).transfers.highlight, Some(0));
        win.press("right", cx);
        assert_eq!(workspace.read(cx).transfers.highlight, Some(right_id));
        win.press("enter", cx);
        win.render_frame(cx);
        assert_eq!(win.find("tx-path").value(), right.path.to_str());
        assert_eq!(win.find("ok").focused(), Some(true));
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(fs::read(source.path.join("send.txt")).unwrap(), b"keep");
    assert!(!left.path.join("send.txt").exists());
    assert!(!right.path.join("send.txt").exists());
}

#[gpui_kit::test]
async fn f5_focuses_copy_and_one_enter_waits_for_scan_but_never_overwrites(
    cx: &mut TestAppContext,
) {
    let mut settings = crate::settings::Settings::read();
    settings.language = "ru";
    settings.configured = true;
    settings.save().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("dest");
    let file = dest.join("sample.txt");
    fs::create_dir(&dest).unwrap();
    fs::write(temp.path().join("sample.txt"), b"new").unwrap();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = workspace(cx, &source).await;
    for key in [
        "ctrl-shift-t",
        "down",
        "enter",
        "tab",
        "home",
        "down",
        "down",
    ] {
        cx.update_window(window, |_, win, cx| win.press(key, cx))
            .unwrap();
        cx.run_until_parked();
    }
    cx.update(|cx| {
        assert_eq!(w.read(cx).destination(cx).unwrap().path, dest);
        assert_eq!(
            w.read(cx).active_pane(cx).current().unwrap().path,
            temp.path().join("sample.txt")
        );
    });
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.simulate_window_resize(
        window,
        gpui_kit::size(gpui_kit::px(800.), gpui_kit::px(540.)),
    );
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("common.copy", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let ok = win.find("ok");
        assert_eq!(ok.focused(), Some(true));
        assert!(ok.visible() && ok.bounds().bottom() <= win.viewport_size().height);
        assert!(win.find("cancel").visible());
        win.click("tx-advanced", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("transfer.include").visible());
        for id in ["ok", "cancel"] {
            let button = win.find(id);
            assert!(button.visible() && button.bounds().bottom() <= win.viewport_size().height);
        }
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    // Keep the GPUI executor parked until we have typed F5, Enter and Escape.
    // Even a small manifest must respect the cancellation before it can enqueue.
    cx.update_window(window, |_, win, cx| {
        win.press("f5", cx);
        assert_eq!(win.find("ok").focused(), Some(true));
        assert_eq!(win.find("tx-source").label(), temp.path().to_str());
        assert_eq!(win.find("tx-path").value(), dest.to_str());
        assert_eq!(win.find("tx-name").value(), Some("sample.txt"));
        assert_eq!(win.find("tx-result").label(), file.to_str());
        win.press("enter", cx);
        assert!(win.find("tx-pending").visible());
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(w.read(cx).transfers.jobs.is_empty()));
    assert!(!file.exists());
    cx.update_window(window, |_, win, cx| {
        win.press("f5", cx);
        win.press("enter", cx);
        assert!(win.find("tx-pending").visible());
    })
    .unwrap();
    wait_for(cx, &w, |w| {
        w.transfers.jobs.len() == 1 && matches!(w.transfers.jobs[0].state, Status::Done)
    });
    assert_eq!(fs::read(&file).unwrap(), b"new");
    fs::write(&file, b"old").unwrap();
    cx.update_window(window, |_, win, cx| win.press("f5", cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("ok").focused(), Some(true));
        assert_eq!(win.find(("tx-entry", 0usize)).label(), Some("sample.txt"));
        win.press("enter", cx);
    })
    .unwrap();
    wait_for(cx, &w, |w| {
        w.transfers.jobs.len() == 2 && w.transfers.jobs[1].progress.waiting()
    });
    assert_eq!(fs::read(&file).unwrap(), b"old");
    wait_for(cx, &w, |w| w.transfers.jobs[1].last_question.is_some());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("transfer.conflict.replace").visible());
        assert!(win.find("transfer.conflict.both").visible());
        win.click("transfer.queue.cancel_job", cx);
    })
    .unwrap();
    finish(cx, &w);
    assert_eq!(fs::read(&file).unwrap(), b"old");
}

#[gpui_kit::test]
async fn copy_keeps_the_chosen_connection_when_another_tab_has_the_same_path(
    cx: &mut TestAppContext,
) {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    fs::write(from.path().join("item"), b"copy").unwrap();
    let tab = Location {
        source: Arc::new(LocalFiles),
        path: to.path().into(),
    };
    let (window, w) = workspace(cx, &tab).await;
    let target = Location {
        source: Arc::new(LocalFiles),
        path: tab.path.clone(),
    };
    assert!(super::same_folder(&tab, &target));
    assert!(!Arc::ptr_eq(&tab.source, &target.source));
    let source = tab.at(from.path().into());
    let entries = source.source.list(from.path()).unwrap();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.create_tab(0, Some(target.clone()), win, cx);
            w.files.get_mut(&w.active).unwrap().title = Some("first".into());
            w.create_tab(w.active, None, win, cx);
            w.files.get_mut(&w.active).unwrap().title = Some("second".into());
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.transfer_entries_to(
                TaskAction::Copy,
                source,
                from.path().display().to_string(),
                entries,
                Some(super::TransferTarget::new(w.active, None)),
                win,
                cx,
            );
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("ok").focused(), Some(true));
        assert_eq!(win.find("tx-destination").label(), Some("second"));
        win.press("shift-tab", cx);
        assert_eq!(win.find("cancel").focused(), Some(true));
        win.press("tab", cx);
        assert_eq!(win.find("ok").focused(), Some(true));
        win.press("enter", cx);
        // A completed job releases its endpoints. Inspect the queued route
        // before the worker can post completion back to the UI.
        let destination = w.read(cx).transfers.jobs[0].endpoints[1].upgrade().unwrap();
        assert!(Arc::ptr_eq(&destination, &target.source));
    })
    .unwrap();
    finish(cx, &w);
    assert_eq!(fs::read(to.path().join("item")).unwrap(), b"copy");
}

#[gpui_kit::test]
async fn unchecked_permanent_deletion_sends_the_file_only_to_trash(cx: &mut TestAppContext) {
    // Use a private trash directory so the test never changes the user's bin.
    struct Trash(tempfile::TempDir);
    impl FileSource for Trash {
        fn can_recycle(&self) -> bool {
            true
        }
        fn is_link(&self, path: &Path) -> io::Result<bool> {
            LocalFiles.is_link(path)
        }
        fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
            LocalFiles.list(folder)
        }
        fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
            LocalFiles.open(path)
        }
        fn recycle(&self, path: &Path) -> io::Result<()> {
            fs::rename(path, self.0.path().join(path.file_name().unwrap()))
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let trash = Arc::new(Trash(tempfile::tempdir().unwrap()));
    fs::write(dir.path().join("keep.txt"), b"keep").unwrap();
    let source = Location {
        source: trash.clone(),
        path: dir.path().into(),
    };
    let (window, owner) = workspace(cx, &source).await;
    for key in ["down", "delete", "enter"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.background_executor
            .advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
    }
    finish(cx, &owner);
    assert!(!dir.path().join("keep.txt").exists());
    assert_eq!(fs::read(trash.0.path().join("keep.txt")).unwrap(), b"keep");
}

async fn check_delete_choice(cx: &mut TestAppContext, permanent_key: &'static str) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sample");
    fs::write(&file, b"keep").unwrap();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    if !source.source.can_recycle() {
        return;
    }
    let (window, _) = workspace(cx, &source).await;
    let press = |cx: &mut TestAppContext, key| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.background_executor
            .advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
    };
    press(cx, "down");
    for (key, permanent) in [("delete", false), (permanent_key, true), ("f8", false)] {
        press(cx, key);
        cx.update_window(window, |_, win, cx| {
            let option = "transfer.delete.permanent";
            win.render_frame(cx);
            assert_eq!(win.find(option).checked(), Some(permanent));
            assert_eq!(
                win.try_find("transfer.delete.skip_confirmation").is_some(),
                permanent
            );
            win.click(option, cx);
            win.render_frame(cx);
            assert_eq!(win.find(option).checked(), Some(!permanent));
            assert_eq!(
                win.try_find("transfer.delete.skip_confirmation").is_some(),
                !permanent
            );
        })
        .unwrap();
        press(cx, "escape");
        assert_eq!(fs::read(&file).unwrap(), b"keep");
    }
}

#[gpui_kit::test]
async fn local_delete_choice_resets_after_cancel(cx: &mut TestAppContext) {
    let key = if cx.update(|cx| cx.platform_info().is_mac()) {
        "cmd-alt-backspace"
    } else {
        "shift-delete"
    };
    check_delete_choice(cx, key).await;
}

#[gpui_kit::test]
async fn mac_delete_choice_uses_option_command_backspace(cx: &mut TestAppContext) {
    let mut platform = cx.update(|cx| cx.platform_info());
    platform.os = gpui_kit::OperatingSystem::Mac;
    cx.set_platform_info(platform);
    check_delete_choice(cx, "cmd-alt-backspace").await;
}

#[gpui_kit::test]
async fn one_pane_move_renames_and_permanent_group_delete_accepts_enter(cx: &mut TestAppContext) {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    fs::write(from.path().join("alpha"), b"contents").unwrap();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: from.path().into(),
    };
    let (window, w) = workspace(cx, &source).await;
    let press = |cx: &mut TestAppContext, key: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if matches!(key, "ok" | "transfer.delete.permanent") {
                win.click(key, cx);
            } else {
                win.press(key, cx);
            }
        })
        .unwrap();
        cx.background_executor
            .advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
    };
    press(cx, "down");
    press(cx, "f6");
    cx.update_window(window, |_, win, cx| {
        assert!(!win.has_active_dialog(cx));
        w.update(cx, |w, cx| w.perform(crate::menus::Item::MoveTo, win, cx));
    })
    .unwrap();
    cx.background_executor
        .advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("tx-path").visible());
        for (id, text) in [
            ("tx-path", to.path().to_str().unwrap()),
            ("tx-name", "beta"),
        ] {
            win.click(id, cx);
            win.press("secondary-a", cx);
            win.input(text, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    press(cx, "ok");
    finish(cx, &w);
    assert_eq!(fs::read(to.path().join("beta")).unwrap(), b"contents");
    assert!(!from.path().join("alpha").exists());
    fs::create_dir(from.path().join("tree")).unwrap();
    fs::write(from.path().join("tree/item"), b"folder").unwrap();
    fs::write(from.path().join("other"), b"file").unwrap();
    press(cx, "ctrl-r");
    press(cx, "ctrl-a");
    press(cx, "delete");
    if source.source.can_recycle() {
        press(cx, "transfer.delete.permanent");
    }
    assert!(from.path().join("other").exists());
    assert!(from.path().join("tree/item").exists());
    press(cx, "enter");
    finish(cx, &w);
    cx.update(|cx| {
        let jobs = &w.read(cx).transfers.jobs;
        assert_eq!(jobs.len(), 2);
        assert!(
            matches!(jobs[1].state, Status::Done),
            "{}",
            jobs[1].summary()
        );
    });
    assert_eq!(fs::read_dir(from.path()).unwrap().count(), 0);
    assert_eq!(fs::read(to.path().join("beta")).unwrap(), b"contents");
}

#[gpui_kit::test]
async fn permanent_delete_remembers_only_confirmed_keyboard_opt_out(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (permit, gate) = mpsc::channel();
    for _ in 0..3 {
        permit.send(()).unwrap();
    }
    let source = Location {
        source: Arc::new(GatedDestination(Mutex::new(gate))),
        path: dir.path().into(),
    };
    check_permanent_delete(cx, source).await;
}

async fn check_permanent_delete(cx: &mut TestAppContext, source: Location) {
    let path = source
        .source
        .child(&source.path, "disposable".as_ref())
        .unwrap();
    let create = || {
        source
            .source
            .write_new(&path, &mut b"delete me".as_slice())
            .unwrap()
    };
    let exists = || source.source.transfer_info(&path).unwrap().is_some();
    create();
    assert!(!source.source.can_recycle());
    let (window, w) = workspace(cx, &source).await;
    let press = |cx: &mut TestAppContext, key| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.background_executor
            .advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
    };
    press(cx, "down");
    for key in ["escape", "enter"] {
        press(cx, "f8");
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("transfer.delete.skip_confirmation").visible());
            assert_eq!(win.find("ok").focused(), Some(true));
        })
        .unwrap();
        press(cx, "tab");
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(
                win.find("transfer.delete.skip_confirmation").focused(),
                Some(true)
            );
        })
        .unwrap();
        press(cx, "space");
        press(cx, key);
        finish(cx, &w);
        assert_eq!(exists(), key == "escape");
        assert_eq!(
            crate::settings::Settings::read()
                .transfer
                .confirm_permanent_delete,
            key == "escape"
        );
    }

    create();
    press(cx, "ctrl-r");
    press(cx, "ctrl-a");
    press(cx, "delete");
    finish(cx, &w);
    assert!(!exists());
    cx.update_window(window, |_, win, cx| {
        assert!(!win.has_active_dialog(cx));
        assert_eq!(w.read(cx).transfers.jobs.len(), 2);
        w.update(cx, |w, cx| {
            let mut next = w.settings.clone();
            next.transfer.confirm_permanent_delete = true;
            next.save().unwrap();
            w.publish_settings(next, cx);
        });
    })
    .unwrap();
    create();
    press(cx, "ctrl-r");
    press(cx, "ctrl-a");
    press(cx, "f8");
    cx.update_window(window, |_, win, cx| assert!(win.has_active_dialog(cx)))
        .unwrap();
    press(cx, "escape");
    assert!(exists());
}

#[gpui_kit::test]
async fn exit_confirms_ssh_even_without_transfers(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = workspace(cx, &folder).await;
    for confirmed in [false, true] {
        cx.update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                if !confirmed {
                    w.settings.restore_layout = false;
                    assert!(w.request_exit(win, cx));
                    w.files.get_mut(&w.active).unwrap().session =
                        Some(crate::remote::Live::for_test("demo", folder.clone()));
                }
                assert!(!w.request_exit(win, cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if confirmed {
                win.click("exit-confirm", cx);
            } else {
                win.press("escape", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(cx.windows().is_empty(), confirmed));
    }
}

#[gpui_kit::test]
async fn exit_keeps_question_on_cancel_and_waits_for_workers(cx: &mut TestAppContext) {
    let from = tempfile::tempdir().unwrap();
    let to = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        fs::write(from.path().join(name), b"new").unwrap();
    }
    fs::write(to.path().join("a"), b"keep").unwrap();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: from.path().into(),
    };
    let (release, gate) = mpsc::channel();
    let blocked = Arc::new(GatedDestination(Mutex::new(gate)));
    let target = Location {
        source: blocked.clone(),
        path: to.path().into(),
    };
    let (window, w) = workspace(cx, &source).await;
    let mut items = source.source.list(&source.path).unwrap().into_iter();
    let mut enqueue =
        |w: &mut Workspace, win: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Workspace>| {
            let mut job = work(
                source.clone(),
                vec![items.next().unwrap()],
                Some(target.clone()),
                TaskAction::Copy,
            );
            job.options.collision = Collision::Ask;
            w.enqueue(job, win, cx);
        };
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.settings.restore_layout = false;
            w.settings.confirm_quit = false;
            w.settings.serial = false;
            enqueue(w, win, cx);
            enqueue(w, win, cx);
        });
    })
    .unwrap();
    wait_for(cx, &w, |w| {
        w.transfers.jobs[0].progress.waiting() && blocked.0.try_lock().is_err()
    });
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.settings.serial = true;
            w.transfers.jobs[1].progress.set_paused(true);
            enqueue(w, win, cx);
            assert!(matches!(w.transfers.jobs[2].state, Status::Queued(_)));
            w.resolve(0, win, cx);
        });
    })
    .unwrap();
    for choice in ["exit-cancel", "exit-review", "exit-confirm"] {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                assert!(!w.request_exit(win, cx));
                assert!(!w.request_exit(win, cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(choice, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let transfers = &w.read(cx).transfers;
            if choice == "exit-confirm" {
                assert!(transfers.jobs.iter().all(|j| j.progress.cancelled()));
                assert!(transfers.busy());
                assert!(win.has_active_dialog(cx));
                assert!(win.notifications(cx).is_empty());
            } else {
                assert!(transfers.jobs[0].progress.waiting());
                assert!(transfers.jobs[1].progress.paused());
                if choice == "exit-review" {
                    assert!(transfers.show_operations_panel && transfers.selected == Some(0));
                    assert!(!win.has_active_dialog(cx));
                } else {
                    assert!(win.find("transfer.conflict.replace").visible());
                }
            }
        })
        .unwrap();
    }
    release.send(()).unwrap();
    finish(cx, &w);
    cx.update(|cx| {
        assert!(cx.windows().is_empty());
        assert!(
            w.read(cx)
                .transfers
                .jobs
                .iter()
                .all(|j| matches!(j.state, Status::Cancelled))
        );
    });
    assert_eq!(fs::read(to.path().join("a")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(to.path()).unwrap().count(), 1);
}

#[gpui_kit::test]
async fn copy_to_folder_changes_the_selected_tab_and_validates_manual_paths(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let folder = |name: &str| {
        let path = root.path().join(name);
        fs::create_dir(&path).unwrap();
        Location {
            path,
            source: Arc::new(LocalFiles),
        }
    };
    let src = folder("источник");
    let other = folder("приёмник");
    let manual = folder("папка с пробелами и очень длинным названием для проверки пути назначения");
    let original = src.path.join("заметка.txt");
    fs::write(&original, b"original").unwrap();
    let (window, w) = workspace(cx, &src).await;
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.create_tab(0, Some(other.clone()), win, cx);
            w.files.get_mut(&w.active).unwrap().title = Some("архив".into());
            w.select_tab(0, win, cx);
        })
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(Arc::<Path>::from(original.as_path()), cx);
        assert!(w.read(cx).destination(cx).is_none());
        w.update(cx, |w, cx| w.perform(crate::menus::Item::CopyTo, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("tx-path").value(), Some(""));
        win.click("tx-destinations", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let target = menu.find_by_label(&format!("архив · {}", other.path.display()));
        menu.click(target.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("tx-destination").label(), Some("архив"));
        assert_eq!(win.find("tx-path").value(), other.path.to_str());
        win.click("tx-path", cx);
        win.press("secondary-a", cx);
        win.input("invalid://unknown", cx);
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        assert!(w.read(cx).transfers.jobs.is_empty());
        for (id, text) in [
            ("tx-path", manual.path.to_str().unwrap()),
            ("tx-name", "копия.txt"),
        ] {
            win.click(id, cx);
            win.press("secondary-a", cx);
            win.input(text, cx);
            assert_eq!(win.find(id).focused(), Some(true));
        }
    })
    .unwrap();
    cx.run_until_parked();
    let expected = manual.path.join("копия.txt");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("tx-result").label(), expected.to_str());
        win.click("ok", cx);
    })
    .unwrap();
    wait_for(cx, &w, |w| {
        w.transfers.jobs.len() == 1 && !w.transfers.busy()
    });
    assert_eq!(fs::read(expected).unwrap(), b"original");
    assert!(original.exists());
    assert!(other.source.list(&other.path).unwrap().is_empty());
}
