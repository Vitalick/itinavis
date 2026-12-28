use super::*;
use crate::controls::count_label;
mod attention;
mod clipboard;
pub(crate) use clipboard::FileDropTarget;
mod decisions;
mod destination;
mod dialog;
mod exit;
mod recovery;
mod scheduling;
mod sound;
mod sync;
use gpui_kit::component::{
    notification::{Notification, NotificationType},
    progress::{Progress, ProgressCircle},
};
use itinavis_files::{
    CopyProgress, Entry, FileSource,
    transfer::{Action as TaskAction, Collision, Manifest, Options, Outcome},
};
use itinavis_files_ui::format_size;
use scheduling::Priority;
#[cfg(test)]
pub(crate) use sound::SIGNAL_COUNT;
pub(crate) use sound::{signal, terminal_bell};
use std::{
    io,
    sync::Weak,
    time::{Duration, Instant},
};

pub(crate) struct TransferTarget {
    tab: crate::tabs::TabId,
    directory: Option<PathBuf>,
    // Explorer search results may contain objects from unrelated folders.
    // A transfer manifest can only represent a single parent.
    more: BTreeMap<PathBuf, Vec<Entry>>,
}

impl TransferTarget {
    pub(crate) fn new(tab: crate::tabs::TabId, directory: Option<PathBuf>) -> Self {
        Self {
            tab,
            directory,
            more: BTreeMap::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct Transfers {
    pub(super) highlight: Option<crate::tabs::TabId>,
    recovery: recovery::Recovery,
    next_id: usize,
    jobs: Vec<Operation>,
    show_operations_panel: bool,
    selected: Option<usize>,
    scroll: ScrollHandle,
    ticker: Option<Task<()>>,
    pub(super) attention: attention::Attention,
    exit: exit::Exit,
    decision: Option<gpui_kit::component::dialog::DialogId>,
}

enum Action {
    Copy(String),
    Move(String),
    Delete,
    Sync(String),
}

struct Operation {
    id: usize,
    priority: Priority,
    rank: usize,
    name: String,
    source: String,
    action: Action,
    progress: Arc<CopyProgress>,
    state: Status,
    endpoints: Vec<Weak<dyn FileSource>>,
    started: Option<Instant>,
    last_question: Option<u64>,
    prompt_conflicts: bool,
}
enum Status {
    Queued(Work),
    Running,
    Done,
    Cancelled,
    Skipped(String),
    Failed(String),
}

#[derive(Clone)]
struct Transfer {
    manifest: Arc<Manifest>,
    target: Option<Location>,
    action: TaskAction,
    options: Options,
    queued: bool,
}

enum Work {
    Files(Transfer),
    // Without a review dialog, the queue owns the scan as well as deletion.
    PermanentDelete(Location, Vec<Entry>),
    Sync(Arc<itinavis_cli::Plan>),
}

impl Work {
    fn refresh_targets(&self) -> (Option<Location>, Option<Location>) {
        match self {
            Self::Files(work) => (
                work.target.clone(),
                (work.action != TaskAction::Copy).then(|| work.manifest.source.clone()),
            ),
            Self::PermanentDelete(source, _) => (None, Some(source.clone())),
            Self::Sync(plan) => (Some(plan.roots()[0].clone()), Some(plan.roots()[1].clone())),
        }
    }

    fn run(self, progress: &CopyProgress) -> io::Result<()> {
        match self {
            Self::Files(work) => {
                work.manifest
                    .execute(work.action, work.target.as_ref(), &work.options, progress)
            }
            Self::PermanentDelete(source, items) => {
                let plan = Manifest::scan(source, items, progress)?;
                plan.prepare(progress);
                plan.execute(TaskAction::Delete, None, &Options::default(), progress)
            }
            Self::Sync(plan) => plan.apply(progress).map(|_| ()),
        }
    }
}

impl Operation {
    fn title(&self) -> String {
        let action = match self.action {
            Action::Copy(_) => "common.copy",
            Action::Move(_) => "common.move",
            Action::Delete => "common.delete",
            Action::Sync(_) => "sync.folders",
        };
        format!("{} · {}", label(action).trim_end_matches('…'), self.name)
    }

    fn running(&self) -> bool {
        matches!(self.state, Status::Running)
    }

    fn meter(&self) -> Option<String> {
        if !self.running() || self.progress.paused() || self.progress.waiting() {
            return None;
        }
        let elapsed = self.started?.elapsed().as_secs_f64().max(0.1);
        let (bytes, total) = self.progress.bytes();
        let speed = bytes as f64 / elapsed;
        if speed < 1. {
            return None;
        }
        let eta = total.map(|total| (total.saturating_sub(bytes) as f64 / speed).ceil() as u64);
        let mut line = format!(
            "{}{}",
            format_size(speed as u64, false),
            label("transfer.queue.rate")
        );
        if let Some(seconds) = eta {
            line.push_str(&format!(
                " · {} {}{}",
                label("transfer.queue.remaining"),
                seconds,
                label("transfer.queue.seconds")
            ));
        }
        Some(line)
    }
    fn transferring(&self) -> bool {
        self.running() && !matches!(self.action, Action::Delete)
    }
    fn pending(&self) -> bool {
        matches!(self.state, Status::Queued(_) | Status::Running)
    }
    fn cancel(&mut self) {
        self.progress.cancel();
        if matches!(self.state, Status::Queued(_)) {
            self.state = Status::Cancelled;
        }
    }

    fn finish(&mut self, result: io::Result<()>) {
        let stats = self.progress.stats();
        self.endpoints.clear();
        self.state = match result {
            Ok(()) if stats.failed > 0 || stats.kept > 0 => {
                Status::Failed(label("transfer.copy.incomplete"))
            }
            Ok(()) if stats.skipped > 0 => Status::Skipped(label("transfer.copy.incomplete")),
            Ok(()) => Status::Done,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && self.transferring() => {
                Status::Skipped(error.to_string())
            }
            Err(_) if self.progress.cancelled() => Status::Cancelled,
            Err(error) => Status::Failed(error.to_string()),
        };
    }

    fn summary(&self) -> String {
        let (files, folders) = self.progress.completed();
        let copied = || {
            let mut parts = Vec::new();
            if files > 0 {
                parts.push(count_label(
                    files,
                    ["files.count.one", "files.count.few", "files.count.many"],
                ));
            }
            if folders > 0 {
                parts.push(count_label(
                    folders,
                    [
                        "files.folders.one",
                        "files.folders.few",
                        "files.folders.many",
                    ],
                ));
            }
            format!("{} {}", label("transfer.actions.copied"), parts.join(", "))
        };
        let result = match &self.state {
            Status::Queued(_) => return label("status.queued"),
            Status::Running => {
                if self.progress.waiting() {
                    return label("transfer.conflict.need_choice");
                }
                return label(match self.action {
                    Action::Copy(_) => "transfer.actions.copy_started",
                    Action::Move(_) => "transfer.actions.move_started",
                    Action::Delete => "transfer.actions.delete_started",
                    Action::Sync(_) => "sync.started",
                });
            }
            Status::Done => {
                let action = match self.action {
                    Action::Copy(_) => copied(),
                    Action::Move(_) => label("transfer.actions.moved"),
                    Action::Delete => return label("transfer.actions.deleted"),
                    Action::Sync(_) => label("sync.done"),
                };
                return format!("{action} · {}", format_size(self.progress.bytes().0, false));
            }
            Status::Cancelled => {
                let stats = self.progress.stats();
                let processed = files + folders + stats.failed + stats.skipped + stats.kept;
                let remaining = (stats.count as u64).saturating_sub(processed);
                format!(
                    "{} · {} {remaining}",
                    label("status.cancelled"),
                    label("transfer.queue.pending")
                )
            }
            Status::Skipped(_) if self.progress.stats().skipped > 0 => {
                if files + folders == 0 {
                    format!(
                        "{} {}",
                        label("transfer.queue.skipped"),
                        self.progress.stats().skipped
                    )
                } else {
                    label("transfer.copy.partial")
                }
            }
            Status::Skipped(_) => label("transfer.actions.conflict_skipped"),
            Status::Failed(_) => label(match self.action {
                Action::Copy(_) => "transfer.actions.copy_error",
                Action::Move(_) => "transfer.actions.move_error",
                Action::Delete => "transfer.actions.delete_error",
                Action::Sync(_) => "sync.failed",
            }),
        };
        if matches!(self.action, Action::Delete) && files + folders > 0 {
            format!(
                "{result} · {} {}",
                label("transfer.actions.deleted"),
                files + folders
            )
        } else if files > 0 || folders > 0 {
            format!("{result} · {}", copied())
        } else {
            result
        }
    }

    fn completion_sound(&self, options: &settings::TransferSettings) -> bool {
        match self.state {
            Status::Done if matches!(self.action, Action::Sync(_)) => options.sound_sync,
            Status::Done => options.sound,
            Status::Failed(_) => options.sound_error,
            Status::Queued(_) | Status::Running | Status::Skipped(_) | Status::Cancelled => false,
        }
    }

    fn notify(
        &self,
        options: &settings::TransferSettings,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let id = self.id;
        if (self.pending() && !options.start_notice) || (!self.pending() && !options.finish_notice)
        {
            window.remove_notification1::<Operation>(id, cx);
            return;
        }
        let owner = cx.weak_entity();
        let severity = match self.state {
            Status::Failed(_) => NotificationType::Error,
            Status::Skipped(_) | Status::Cancelled => NotificationType::Warning,
            Status::Done => NotificationType::Success,
            _ => NotificationType::Info,
        };
        let title = self.title();
        let details = format!("{} · {title}", label("transfer.details"));
        let finished = !self.pending();
        window.push_notification(
            Notification::new()
                .id1::<Operation>(id)
                .placement(Anchor::BottomLeft)
                .with_type(severity)
                .title(self.summary())
                .content(move |_, _, _| {
                    div()
                        .text_sm()
                        .truncate()
                        .child(title.clone())
                        .into_any_element()
                })
                .action(move |_, window, cx| {
                    let owner = owner.clone();
                    Button::new(("transfer-details", id))
                        .ghost()
                        .accessibility_label(details.clone())
                        .label(label("transfer.details"))
                        .tooltip(format!(
                            "{}  {}",
                            label("transfer.title"),
                            itinavis::shortcut("Ctrl+J")
                        ))
                        .on_click(move |_, window, cx| {
                            window.remove_notification1::<Operation>(id, cx);
                            let _ = owner.update(cx, |w, cx| {
                                w.transfers.reveal(id);
                                if finished {
                                    w.transfer_log(id, window, cx);
                                }
                                cx.notify();
                            });
                        })
                        .into_kit(window, cx)
                })
                .autohide(options.seconds == 5),
            cx,
        );
        if !matches!(options.seconds, 0 | 5) {
            let timeout = Duration::from_secs(u64::from(options.seconds));
            let phase = std::mem::discriminant(&self.state);
            cx.spawn_in(window, async move |owner, cx| {
                cx.background_executor().timer(timeout).await;
                let _ = owner.update_in(cx, |w, win, cx| {
                    if w.transfers
                        .jobs
                        .iter()
                        .any(|j| j.id == id && std::mem::discriminant(&j.state) == phase)
                    {
                        win.remove_notification1::<Operation>(id, cx);
                    }
                });
            })
            .detach();
        }
    }
}

impl Drop for Transfers {
    fn drop(&mut self) {
        for job in &self.jobs {
            if job.running() {
                job.progress.cancel();
            }
        }
    }
}

impl Transfers {
    #[cfg(test)]
    pub(crate) fn add_test_operation(&mut self, source: &Arc<dyn FileSource>, name: &str) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.jobs.push(Operation {
            id,
            priority: Priority::Normal,
            rank: id,
            name: name.into(),
            source: String::new(),
            action: Action::Copy(String::new()),
            progress: Arc::default(),
            state: Status::Running,
            endpoints: vec![Arc::downgrade(source)],
            started: Some(Instant::now()),
            last_question: None,
            prompt_conflicts: false,
        });
        id
    }

    pub(super) fn active_for(&self, source: &Arc<dyn FileSource>) -> Vec<String> {
        let endpoint = Arc::downgrade(source);
        self.jobs
            .iter()
            .filter(|job| job.pending() && job.endpoints.iter().any(|e| e.ptr_eq(&endpoint)))
            .map(Operation::title)
            .collect()
    }

    fn reveal(&mut self, id: usize) {
        if let Some(index) = self.ordered().iter().position(|job| job.id == id) {
            self.show_operations_panel = true;
            self.selected = Some(id);
            self.scroll
                .scroll_to_top_of_item(index + self.recovery.row_count());
        }
    }

    fn next(&mut self, serial: bool) -> Option<(usize, Work, Arc<CopyProgress>)> {
        let limit = if serial { 1 } else { 2 };
        let running = self
            .jobs
            .iter()
            .filter(|j| j.running() && !j.progress.waiting())
            .count();
        if running >= limit
            || self
                .jobs
                .iter()
                .any(|j| j.running() && matches!(j.action, Action::Sync(_)))
        {
            return None;
        }
        let idle = !self.jobs.iter().any(Operation::running);
        let op = self
            .jobs
            .iter_mut()
            .filter(|j| {
                !j.progress.paused()
                    && match &j.state {
                        Status::Queued(Work::Files(work)) => !work.queued || running == 0,
                        Status::Queued(Work::PermanentDelete(..)) => true,
                        Status::Queued(Work::Sync(_)) => idle,
                        _ => false,
                    }
            })
            .min_by_key(|j| (j.priority, j.rank))?;
        let Status::Queued(transfer) = std::mem::replace(&mut op.state, Status::Running) else {
            return None;
        };
        op.started = Some(Instant::now());
        Some((op.id, transfer, op.progress.clone()))
    }
    pub(super) fn busy(&self) -> bool {
        self.jobs.iter().any(Operation::pending)
    }
}

fn ratio(parts: impl Iterator<Item = (u64, Option<u64>)>) -> Option<f32> {
    let mut total = 0u128;
    let mut done = 0u128;
    for (bytes, size) in parts {
        total += u128::from(size?);
        done += u128::from(bytes);
    }
    (total > 0).then(|| (100. * done as f64 / total as f64).min(99.9) as f32)
}

fn file_percent(bytes: u64, limit: u64) -> f32 {
    if bytes >= limit {
        100.
    } else {
        (100. * bytes as f64 / limit as f64).min(99.9) as f32
    }
}

impl Workspace {
    pub(super) fn destination<'a>(&self, cx: &'a App) -> Option<&'a Location> {
        let id = self.transfer_targets(cx).first()?.tab;
        Some(self.files[&id].pane.read(cx).folder())
    }

    fn enqueue(&mut self, work: Transfer, window: &mut Window, cx: &mut Context<Self>) {
        self.enqueue_copy(work, None, window, cx);
    }

    fn enqueue_copy(
        &mut self,
        work: Transfer,
        ticket: Option<Arc<recovery::Ticket>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.enqueue_files(Work::Files(work), ticket, window, cx);
    }

    fn enqueue_files(
        &mut self,
        work: Work,
        ticket: Option<Arc<recovery::Ticket>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.transfers.exit.stopping() {
            return;
        }
        let (source, items, target) = match &work {
            Work::Files(files) => (
                &files.manifest.source,
                files.manifest.entries(),
                files.target.as_ref().map(|t| (t, files.action)),
            ),
            Work::PermanentDelete(source, items) => (source, items.as_slice(), None),
            Work::Sync(_) => unreachable!("sync plans have a separate queue entry"),
        };
        let name = match items {
            [item] => item
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            _ => format!("{} · {}", label("status.items"), items.len()),
        };
        let mut endpoints = vec![Arc::downgrade(&source.source)];
        let action = if let Some((target, task)) = target {
            endpoints.push(Arc::downgrade(&target.source));
            let path = self.describe(target, cx);
            if task == TaskAction::Move {
                Action::Move(path)
            } else {
                Action::Copy(path)
            }
        } else {
            Action::Delete
        };
        let id = self.transfers.next_id;
        self.transfers.next_id += 1;
        let progress = self.transfer_progress(cx);
        if let Work::Files(files) = &work {
            files.manifest.prepare(&progress);
            self.prepare_recovery(id, files, &progress, ticket, window, cx);
        }
        self.transfers.jobs.push(Operation {
            id,
            priority: Priority::Normal,
            rank: id,
            name,
            source: self.describe(source, cx),
            action,
            progress,
            prompt_conflicts: matches!(&work, Work::Files(f) if f.action == TaskAction::Copy && !f.queued),
            state: Status::Queued(work),
            endpoints,
            started: None,
            last_question: None,
        });
        self.schedule_transfers(window, cx);
        if let Some(op) = self.transfers.jobs.last()
            && matches!(op.state, Status::Queued(_))
        {
            op.notify(&self.settings.transfer, window, cx);
        }
    }

    fn finish_transfer(
        &mut self,
        id: usize,
        result: io::Result<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(op) = self
            .transfers
            .jobs
            .iter_mut()
            .find(|job| job.id == id && job.running())
        {
            op.finish(result);
            self.transfers.recovery.retire(op, cx);
            if !self.transfers.exit.stopping() {
                // Emit once at the state transition, independent of toast visibility.
                signal(op.completion_sound(&self.settings.transfer));
                op.notify(&self.settings.transfer, window, cx);
            }
        }
    }

    pub(super) fn schedule_transfers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.transfers.exit.stopping()
            || !self
                .transfers
                .jobs
                .iter()
                .any(|j| j.running() && j.progress.waiting())
        {
            self.transfers.attention.clear(window);
        }
        while let Some((id, work, progress)) = self.transfers.next(self.settings.serial) {
            let (target, moved_from) = work.refresh_targets();
            let moving_files =
                matches!(&work, Work::Files(files) if files.action == TaskAction::Move);
            // A paused or slow network stream must not occupy a GPUI executor thread.
            let (done, receiver) = async_channel::bounded(1);
            let preparing = self.transfers.recovery.preparing.remove(&id);
            let worker = std::thread::Builder::new()
                .name(format!("transfer-{id}"))
                .spawn(move || {
                    if let Some(ready) = preparing
                        && ready.recv_blocking().is_err()
                    {
                        let _ = done.send_blocking(Err(io::ErrorKind::ConnectionAborted.into()));
                        return;
                    }
                    let _ = done.send_blocking(work.run(&progress));
                });
            if worker.is_ok()
                && let Some(op) = self.transfers.jobs.iter().find(|job| job.id == id)
            {
                op.notify(&self.settings.transfer, window, cx);
            }
            cx.spawn_in(window, async move |owner, cx| {
                let result = match worker {
                    Ok(worker) => {
                        let result = receiver.recv().await;
                        // The worker has left file I/O. Wait for thread cleanup off the UI thread.
                        cx.background_executor()
                            .spawn(async move {
                                let _ = worker.join();
                            })
                            .await;
                        result.unwrap_or_else(|_| Err(std::io::ErrorKind::BrokenPipe.into()))
                    }
                    Err(error) => Err(error),
                };
                let _ = owner.update_in(cx, |w, window, cx| {
                    w.finish_transfer(id, result, window, cx);
                    if w.transfers.exit.stopping() {
                        w.close_when_idle(window, cx);
                        return;
                    }
                    if let Some(target) = target {
                        w.refresh_location(&target, cx);
                    }
                    if let Some(source) = moved_from {
                        w.refresh_location(&source, cx);
                        // The drag may have started in another window. Its
                        // native loop ended before the user confirmed the move.
                        if moving_files {
                            for other in Self::other_workspaces(cx) {
                                other.update(cx, |w, cx| w.refresh_location(&source, cx));
                            }
                        }
                    }
                    w.schedule_transfers(window, cx);
                });
            })
            .detach();
        }
        if !self
            .transfers
            .jobs
            .iter()
            .any(|j| j.running() && !j.progress.paused())
        {
            self.transfers.ticker = None;
        } else if self.transfers.ticker.is_none() {
            self.transfers.ticker = Some(cx.spawn_in(window, async move |owner, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    if owner
                        .update_in(cx, |w, win, cx| {
                            let pending = w.transfers.jobs.iter_mut().find_map(|job| {
                                let question = job.progress.question()?;
                                if job.last_question == Some(question.id) {
                                    return None;
                                }
                                job.last_question = Some(question.id);
                                use itinavis_files::transfer::Issue;
                                let conflict = matches!(
                                    question.issue,
                                    Issue::SameItem
                                        | Issue::File
                                        | Issue::Folder
                                        | Issue::DifferentKinds
                                );
                                Some((job.id, job.prompt_conflicts && conflict))
                            });
                            if let Some((id, prompt)) = pending {
                                if !w.transfers.exit.stopping() {
                                    w.transfers.attention.request(win);
                                }
                                if prompt
                                    && !w.transfers.exit.stopping()
                                    && win.is_window_active()
                                    && !win.has_active_dialog(cx)
                                {
                                    w.resolve(id, win, cx);
                                } else {
                                    w.transfers.reveal(id);
                                }
                                w.schedule_transfers(win, cx);
                            }
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        cx.notify();
    }

    pub(super) fn refresh_location(&self, target: &Location, cx: &mut Context<Self>) {
        self.refresh_panes(target, None, cx)
    }

    pub(super) fn refresh_panes(
        &self,
        target: &Location,
        select: Option<(&Entity<FilePane>, &std::path::Path)>,
        cx: &mut Context<Self>,
    ) {
        for slot in self.files.values() {
            let pane = slot.pane.read(cx);
            if same_folder(pane.folder(), target)
                || (pane.branch_view()
                    && pane.folder().same_storage(target)
                    && target.path.starts_with(&pane.folder().path))
            {
                slot.pane.update(cx, |p, cx| {
                    if let Some((pane, path)) = select
                        && pane == &slot.pane
                    {
                        p.reload_selecting(path.to_owned(), cx);
                    } else {
                        p.reload(cx);
                    }
                });
            } else {
                slot.pane.update(cx, |p, cx| p.invalidate_sizes(target, cx));
            }
        }
    }

    pub(super) fn toggle_transfers(&mut self, cx: &mut Context<Self>) {
        self.transfers.show_operations_panel = !self.transfers.show_operations_panel;
        self.transfers.selected = None;
        cx.notify();
    }

    pub(super) fn operations_button(&self, cx: &Context<Self>) -> Button {
        let running = self.transfers.jobs.iter().filter(|j| j.running());
        let count = self.transfers.jobs.iter().filter(|j| j.pending()).count();
        let paused = !running.clone().any(|j| !j.progress.paused());
        let value = ratio(running.clone().map(|j| j.progress.bytes()));
        let failed = self
            .transfers
            .jobs
            .iter()
            .any(|j| matches!(j.state, Status::Failed(_)));
        let button = Button::new("operations")
            .small()
            .size_6()
            .p_0()
            .ghost()
            .selected(self.transfers.show_operations_panel)
            .toggled(self.transfers.show_operations_panel)
            .accessibility_label(label("transfer.title"))
            .tooltip(format!(
                "{}  {}",
                label("transfer.title"),
                itinavis::shortcut("Ctrl+J")
            ))
            .on_click(cx.listener(|w, _, _, cx| w.toggle_transfers(cx)));
        if running.clone().any(|j| j.progress.waiting()) {
            return button
                .icon(IconName::TriangleAlert)
                .text_color(cx.theme().warning)
                .tooltip(format!(
                    "{}  {}",
                    label("transfer.conflict.need_choice"),
                    itinavis::shortcut("Ctrl+J")
                ));
        }
        if self.transfers.busy() && paused {
            button.icon(assets::IconName::Pause).tooltip(format!(
                "{} · {} · {count}  {}",
                label("transfer.title"),
                label("status.paused"),
                itinavis::shortcut("Ctrl+J")
            ))
        } else if count > 0 {
            let total = value.map_or_else(|| count.to_string(), |v| format!("{}%", v as u32));
            let current = running
                .filter(|job| !job.progress.paused())
                .find_map(|job| {
                    let (stats, (done, _)) = job.progress.snapshot();
                    let (bytes, limit) = stats.file_bytes(done).filter(|_| stats.count > 1)?;
                    let text = limit.map_or_else(
                        || format_size(bytes, false),
                        |n| format!("{}%", file_percent(bytes, n) as u32),
                    );
                    Some((
                        format!("{} · {text}", stats.current.display()),
                        limit.map(|n| file_percent(bytes, n)),
                    ))
                });
            // The outer ring shows the whole queue. For a batch, the inner
            // ring tracks the current file, without resizing the title bar.
            let caption = format!("{} · {total}", label("transfer.title"));
            let mut tip = format!("{caption}  {}", itinavis::shortcut("Ctrl+J"));
            let mut ring = ProgressCircle::new("combined")
                .large()
                .accessibility_label(caption.clone())
                .loading(value.is_none())
                .value(value.unwrap_or_default());
            if let Some((path, percent)) = current {
                tip.push('\n');
                tip.push_str(&path);
                ring = ring.child(
                    div()
                        .id("tx-current-file")
                        .test_support()
                        .aria_label(path)
                        .child(
                            ProgressCircle::new("file-progress")
                                .size(rems(0.65))
                                .loading(percent.is_none())
                                .value(percent.unwrap_or_default()),
                        ),
                );
            }
            button.accessibility_label(caption).tooltip(tip).child(ring)
        } else {
            button
                .icon(assets::IconName::ArrowLeftRight)
                .when(failed, |b| b.text_color(cx.theme().danger))
                .when(!self.transfers.jobs.is_empty(), |b| {
                    let state = if failed {
                        label("status.error")
                    } else {
                        self.transfers.jobs.len().to_string()
                    };
                    b.tooltip(format!(
                        "{} · {state}  {}",
                        label("transfer.title"),
                        itinavis::shortcut("Ctrl+J")
                    ))
                })
        }
    }

    pub(super) fn operations_panel(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.transfers.show_operations_panel {
            return None;
        }
        let jobs = &self.transfers.jobs;
        let ordered = self.transfers.ordered();
        let entries = ordered.iter().copied().enumerate().map(|(index, job)| {
            let (stats, (done, total)) = job.progress.snapshot();
            let percent = ratio(std::iter::once((done, total)));
            let id = job.id;
            let controllable = job.pending();
            let waiting = job.progress.waiting();
            let (files, folders) = job.progress.completed();
            let count = files + folders;
            let summary = format!(
                "{} {count}/{} · {} {} · {} {}",
                label("status.complete"),
                stats.count,
                label("transfer.queue.skipped"),
                stats.skipped,
                label("status.error"),
                stats.failed + stats.kept
            );
            let status = match &job.state {
                Status::Running if job.progress.cancelled() => label("status.cancelling"),
                Status::Running if waiting => label("transfer.conflict.need_choice"),
                Status::Running | Status::Queued(_) if job.progress.paused() => {
                    format!("{} · {}", label("status.paused"), format_size(done, false))
                }
                Status::Running if controllable => format!(
                    "{} / {}",
                    format_size(done, false),
                    total.map_or_else(|| "…".into(), |s| format_size(s, false))
                ),
                Status::Skipped(error) | Status::Failed(error) => {
                    format!("{} · {error}", job.summary())
                }
                _ => job.summary(),
            };
            let target = match &job.action {
                Action::Copy(target) | Action::Move(target) => Some(("transfer.to", target)),
                Action::Sync(target) => Some(("sync.peer", target)),
                Action::Delete => None,
            };
            div()
                .id(("transfer", id))
                .p_3()
                .flex()
                .flex_col()
                .gap_1()
                .border_t_1()
                .border_color(cx.theme().border)
                .when(self.transfers.selected == Some(id), |d| {
                    d.bg(cx.theme().list_active)
                        .border_color(cx.theme().primary)
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(job.title()),
                        )
                        .when(matches!(job.state, Status::Queued(_)), |d| {
                            d.child(self.queue_actions(job, index, &ordered, cx))
                        })
                        .when(waiting, |d| {
                            d.child(
                                Button::new(("decide", id))
                                    .primary()
                                    .small()
                                    .label(label("transfer.conflict.decide"))
                                    .on_click(
                                        cx.listener(move |w, _, win, cx| w.resolve(id, win, cx)),
                                    ),
                            )
                        })
                        .when(controllable && !waiting, |d| {
                            let paused = job.progress.paused();
                            d.child(
                                Button::new(("pause", id))
                                    .small()
                                    .ghost()
                                    .label(label(if paused {
                                        "common.resume"
                                    } else {
                                        "common.pause"
                                    }))
                                    .disabled(job.progress.cancelled())
                                    .on_click(cx.listener(move |w, _, window, cx| {
                                        if let Some(j) =
                                            w.transfers.jobs.iter().find(|j| j.id == id)
                                        {
                                            j.progress.set_paused(!paused);
                                        }
                                        w.schedule_transfers(window, cx);
                                    })),
                            )
                        })
                        .when(controllable, |d| {
                            d.child(
                                Button::new(("cancel", id))
                                    .small()
                                    .ghost()
                                    .label(label("common.cancel"))
                                    .disabled(job.progress.cancelled())
                                    .on_click(cx.listener(move |w, _, window, cx| {
                                        if let Some(j) =
                                            w.transfers.jobs.iter_mut().find(|j| j.id == id)
                                        {
                                            j.cancel();
                                            if matches!(j.state, Status::Cancelled) {
                                                w.transfers.recovery.retire(j, cx);
                                                j.notify(&w.settings.transfer, window, cx);
                                            }
                                        }
                                        w.schedule_transfers(window, cx);
                                    })),
                            )
                        }),
                )
                .children(
                    std::iter::once(("transfer.from", &job.source))
                        .chain(target)
                        .map(|(key, path)| {
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("{} · {path}", label(key)))
                        }),
                )
                .when(job.running(), |d| {
                    d.child(
                        Progress::new(("progress", id))
                            .small()
                            .accessibility_label(job.title())
                            .loading(percent.is_none() && !job.progress.paused())
                            .value(percent.unwrap_or_default()),
                    )
                })
                .when(
                    job.running() && !stats.current.as_os_str().is_empty(),
                    |d| {
                        let file = stats.file_bytes(done).filter(|_| stats.count > 1);
                        d.child(
                            div()
                                .id(("tx-current-path", id))
                                .test_support()
                                .aria_label(stats.current.display().to_string())
                                .flex()
                                .gap_2()
                                .items_center()
                                .text_xs()
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .truncate()
                                        .child(stats.current.display().to_string()),
                                )
                                .when_some(file, |d, (bytes, limit)| {
                                    let size = format_size(bytes, false);
                                    d.child(match limit {
                                        Some(n) => format!("{size} / {}", format_size(n, false)),
                                        None => size,
                                    })
                                }),
                        )
                        .when_some(file, |d, (bytes, limit)| {
                            let percent = limit.map_or(0., |n| file_percent(bytes, n));
                            d.child(
                                Progress::new(("file-progress", id))
                                    .small()
                                    .accessibility_label(stats.current.display().to_string())
                                    .loading(limit.is_none() && !job.progress.paused())
                                    .value(percent),
                            )
                        })
                    },
                )
                .when_some(job.meter(), |d, meter| {
                    d.child(div().text_xs().child(meter))
                })
                .when(stats.count > 0, |d| d.child(div().text_xs().child(summary)))
                .when(job.progress.log_count() > 0 || !controllable, |d| {
                    d.child(
                        Button::new(("tx-log", id))
                            .small()
                            .ghost()
                            .justify_start()
                            .label(label("transfer.log"))
                            .on_click(
                                cx.listener(move |w, _, win, cx| w.transfer_log(id, win, cx)),
                            ),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .when(matches!(job.state, Status::Failed(_)), |d| {
                            d.text_color(cx.theme().danger)
                        })
                        .when(matches!(job.state, Status::Skipped(_)), |d| {
                            d.text_color(cx.theme().warning)
                        })
                        .child(status),
                )
        });
        Some(
            div()
                .absolute()
                .top_12()
                .right_2()
                .w(rems(32.))
                .max_w(relative(0.95))
                .max_h(relative(0.75))
                .flex()
                .flex_col()
                .occlude()
                .bg(cx.theme().popover)
                .text_color(cx.theme().popover_foreground)
                .shadow_lg()
                .border_1()
                .border_color(cx.theme().border)
                .rounded_lg()
                .text_sm()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .p_3()
                        .child(div().flex_1().child(label("transfer.title")))
                        .child(self.rate_button(cx))
                        .child(
                            Button::new("clear")
                                .ghost()
                                .small()
                                .disabled(jobs.iter().all(Operation::pending))
                                .label(label("transfer.clear"))
                                .on_click(cx.listener(|w, _, window, cx| {
                                    w.transfers.jobs.retain(|job| {
                                        if job.pending() {
                                            return true;
                                        }
                                        window.remove_notification1::<Operation>(job.id, cx);
                                        false
                                    });
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("hide-ops")
                                .ghost()
                                .small()
                                .icon(IconName::Close)
                                .accessibility_label(label("common.dismiss"))
                                .on_click(cx.listener(|w, _, _, cx| w.toggle_transfers(cx))),
                        ),
                )
                .child(
                    div()
                        .id("jobs")
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.transfers.scroll)
                        .children(self.recovery_rows(cx))
                        .children(entries)
                        .when(jobs.is_empty() && self.transfers.recovery.empty(), |d| {
                            d.child(div().p_3().child(label("transfer.empty")))
                        }),
                )
                .with_animation("transfers-enter", crate::commands::opening(), |d, t| {
                    d.opacity(t)
                })
                .into_any_element(),
        )
    }

    pub(super) fn dismiss_operations(&mut self) -> bool {
        self.transfers.selected = None;
        std::mem::take(&mut self.transfers.show_operations_panel)
    }
}

fn same_folder(a: &Location, b: &Location) -> bool {
    if !a.same_storage(b) {
        return false;
    }
    let (a_path, b_path) = (a.storage_path(), b.storage_path());
    if a.source.is_remote() || b.source.is_remote() {
        a_path == b_path
    } else {
        itinavis_files::same_local_path(&a_path, &b_path)
    }
}

#[cfg(test)]
mod notifications;

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn queue_honors_capacity_pause_cancel_and_order() {
        let mut transfers = Transfers::default();
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("file"), b"a").unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        let manifest = Arc::new(
            Manifest::scan(
                folder.clone(),
                folder.source.list(&folder.path).unwrap(),
                &CopyProgress::default(),
            )
            .unwrap(),
        );
        for id in 0..7 {
            transfers.jobs.push(Operation {
                id,
                priority: Priority::Normal,
                rank: id,
                name: String::new(),
                source: String::new(),
                action: Action::Copy(String::new()),
                progress: Arc::default(),
                endpoints: Vec::new(),
                started: None,
                last_question: None,
                prompt_conflicts: false,
                state: Status::Queued(Work::Files(Transfer {
                    manifest: manifest.clone(),
                    target: Some(folder.clone()),
                    action: TaskAction::Copy,
                    options: Options::default(),
                    queued: false,
                })),
            });
        }
        assert_eq!(transfers.next(true).unwrap().0, 0);
        assert!(transfers.next(true).is_none());
        transfers.jobs[1].progress.set_paused(true);
        transfers.jobs[2].cancel();
        assert_eq!(transfers.next(false).unwrap().0, 3);
        assert!(transfers.next(false).is_none());
        transfers.jobs[0].state = Status::Done;
        transfers.jobs[1].progress.set_paused(false);
        assert_eq!(transfers.next(false).unwrap().0, 1);
        assert!(matches!(transfers.jobs[2].state, Status::Cancelled));
        transfers.jobs[1].state = Status::Done;
        transfers.jobs[3].state = Status::Done;
        transfers.set_priority(4, Priority::Low);
        transfers.set_priority(2, Priority::High);
        assert!(transfers.jobs[2].priority == Priority::Normal);
        transfers.set_priority(6, Priority::High);
        assert_eq!(transfers.next(false).unwrap().0, 6);
        assert_eq!(transfers.next(false).unwrap().0, 5);
        transfers.jobs[6].state = Status::Done;
        assert_eq!(transfers.next(false).unwrap().0, 4);
    }
    #[::core::prelude::v1::test]
    fn aggregate_is_weighted_by_bytes() {
        assert_eq!(ratio([(1, Some(1)), (2, Some(9))].into_iter()), Some(30.));
        assert_eq!(ratio([(0, None), (2, Some(9))].into_iter()), None);
        assert_eq!(ratio([(0, Some(0))].into_iter()), None);
    }
}
