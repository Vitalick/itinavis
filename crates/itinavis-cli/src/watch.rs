//! Local changes trigger complete re-comparison. No event is a deletion order.
use super::{invalid, job::Job, run_job};
use clap::ArgMatches;
use itinavis_files::CopyProgress;
use notify::{Event, EventKind, RecursiveMode, Watcher};
use serde_json::Value;
use std::{
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

pub(super) fn execute(job: &Job, args: &ArgMatches) -> io::Result<Value> {
    let cancel = args.get_one::<String>("cancel-file").map(Path::new);
    let watching = args.get_flag("watch");
    if !watching {
        return once(job, args, cancel);
    }
    let (wake, events) = mpsc::sync_channel(1);
    let failure = Arc::new(AtomicBool::new(false));
    let failed = failure.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        match event {
            Ok(event) if matches!(event.kind, EventKind::Access(_)) => return,
            Err(_) => failed.store(true, Ordering::Release),
            _ => {}
        }
        let _ = wake.try_send(());
    })
    .map_err(io::Error::other)?;
    for folder in [&job.left, &job.right] {
        if folder.contains("://") {
            return Err(invalid("watch requires two local folders"));
        }
        watcher
            .watch(Path::new(folder), RecursiveMode::Recursive)
            .map_err(io::Error::other)?;
    }
    let mut previous_token = None;
    loop {
        check(cancel)?;
        if failure.load(Ordering::Acquire) {
            return Err(io::Error::other("folder watcher failed"));
        }
        let result = once(job, args, cancel)?;
        let token = result["token"].as_str().map(str::to_owned);
        if token != previous_token {
            println!("{result}");
            previous_token = token;
        }
        let mut first: Option<Instant> = None;
        loop {
            check(cancel)?;
            match events.recv_timeout(Duration::from_millis(250)) {
                Ok(()) => {
                    first.get_or_insert_with(Instant::now);
                }
                Err(RecvTimeoutError::Timeout) if first.is_some() => break,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("watcher disconnected"));
                }
            }
            if first.is_some_and(|t| t.elapsed() >= Duration::from_secs(2)) {
                break;
            }
        }
    }
}

fn check(cancel: Option<&Path>) -> io::Result<()> {
    if let Some(path) = cancel
        && path.try_exists()?
    {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "job cancelled"));
    }
    Ok(())
}

fn once(job: &Job, args: &ArgMatches, cancel: Option<&Path>) -> io::Result<Value> {
    let progress = CopyProgress::default();
    cancellable(
        cancel,
        || progress.cancel(),
        || run_job(job, false, args, &progress, usize::MAX),
    )
}

pub(super) fn cancellable<R>(
    cancel: Option<&Path>,
    on_cancel: impl FnOnce() + Send,
    work: impl FnOnce() -> io::Result<R>,
) -> io::Result<R> {
    check(cancel)?;
    if cancel.is_none() {
        return work();
    }
    thread::scope(|scope| {
        let (stop, rx) = mpsc::channel::<()>();
        scope.spawn(move || {
            while matches!(
                rx.recv_timeout(Duration::from_millis(150)),
                Err(RecvTimeoutError::Timeout)
            ) {
                if check(cancel).is_err() {
                    on_cancel();
                    break;
                }
            }
        });
        let result = work();
        drop(stop);
        result
    })
}
