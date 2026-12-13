use super::*;
use gpui_kit::component::{
    notification::{Notification, NotificationType},
    progress::{Progress, ProgressCircle},
};
use itinavis_files::{CopyProgress, Entry, Kind, copy_items};
use itinavis_files_ui::format_size;
use std::{io, time::Duration};

#[derive(Default)]
pub(super) struct Transfers {
    next_id: usize,
    jobs: Vec<Operation>,
    open: bool,
    selected: Option<usize>,
    scroll: ScrollHandle,
    ticker: Option<Task<()>>,
}

enum Action {
    Copy(String),
    Move(String),
    Delete,
}

struct Operation {
    id: usize,
    name: String,
    source: String,
    action: Action,
    progress: Arc<CopyProgress>,
    state: Status,
}
enum Status {
    Queued(Transfer),
    Running,
    Done,
    Cancelled,
    Skipped(String),
    Failed(String),
}

struct Transfer {
    source: Location,
    items: Vec<Entry>,
    target: Location,
    move_file: bool,
}

impl Transfer {
    fn run(self, progress: &CopyProgress) -> std::io::Result<()> {
        let remove = self.move_file.then(|| self.items[0].path.clone());
        copy_items(&self.source, self.items, &self.target, progress)?;
        if let Some(path) = remove {
            progress.checkpoint()?;
            self.source.source.remove(&path, Kind::File)?;
        }
        Ok(())
    }
}

impl Operation {
    fn title(&self) -> String {
        let action = match self.action {
            Action::Copy(_) => "copy",
            Action::Move(_) => "move",
            Action::Delete => "delete",
        };
        format!("{} · {}", label(action).trim_end_matches('…'), self.name)
    }

    fn running(&self) -> bool {
        matches!(self.state, Status::Running)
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
        self.state = match result {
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
                parts.push(count_label(files, ["file_one", "file_few", "file_many"]));
            }
            if folders > 0 {
                parts.push(count_label(
                    folders,
                    ["folder_one", "folder_few", "folder_many"],
                ));
            }
            format!("{} {}", label("copied"), parts.join(", "))
        };
        let result = match &self.state {
            Status::Queued(_) => return label("queued"),
            Status::Running => {
                return label(match self.action {
                    Action::Copy(_) => "copy_started",
                    Action::Move(_) => "move_started",
                    Action::Delete => "delete_started",
                });
            }
            Status::Done => {
                let action = match self.action {
                    Action::Copy(_) => copied(),
                    Action::Move(_) => label("moved"),
                    Action::Delete => return label("deleted"),
                };
                return format!("{action} · {}", format_size(self.progress.bytes().0, false));
            }
            Status::Cancelled => label("cancelled"),
            Status::Skipped(_) => label("conflict_skipped"),
            Status::Failed(_) => label(match self.action {
                Action::Copy(_) => "copy_error",
                Action::Move(_) => "move_error",
                Action::Delete => "delete_error",
            }),
        };
        if files > 0 || folders > 0 {
            format!("{result} · {}", copied())
        } else {
            result
        }
    }

    fn notify(&self, window: &mut Window, cx: &mut Context<Workspace>) {
        let id = self.id;
        let owner = cx.weak_entity();
        let severity = match self.state {
            Status::Failed(_) => NotificationType::Error,
            Status::Skipped(_) | Status::Cancelled => NotificationType::Warning,
            Status::Done => NotificationType::Success,
            _ => NotificationType::Info,
        };
        let title = self.title();
        let details = format!("{} · {title}", label("transfer_details"));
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
                .action(move |_, _, _| {
                    let owner = owner.clone();
                    Button::new(("transfer-details", id))
                        .ghost()
                        .accessibility_label(details.clone())
                        .label(label("transfer_details"))
                        .tooltip(format!("{}  Ctrl+J", label("operations")))
                        .on_click(move |_, window, cx| {
                            window.remove_notification1::<Operation>(id, cx);
                            let _ = owner.update(cx, |w, cx| {
                                w.transfers.reveal(id);
                                cx.notify();
                            });
                        })
                })
                .autohide(true),
            cx,
        );
    }
}

fn count_label(count: u64, forms: [&str; 3]) -> String {
    let form = if gpui_kit::component::locale().starts_with("ru") {
        match (count % 100, count % 10) {
            (11..=14, _) => 2,
            (_, 1) => 0,
            (_, 2..=4) => 1,
            _ => 2,
        }
    } else {
        usize::from(count != 1)
    };
    format!("{count} {}", label(forms[form]))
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
    fn reveal(&mut self, id: usize) {
        if let Some(index) = self.jobs.iter().rev().position(|job| job.id == id) {
            self.open = true;
            self.selected = Some(id);
            self.scroll.scroll_to_top_of_item(index);
        }
    }

    fn next(&mut self, serial: bool) -> Option<(usize, Transfer, Arc<CopyProgress>)> {
        let limit = if serial { 1 } else { 2 };
        if self.jobs.iter().filter(|j| j.transferring()).count() >= limit {
            return None;
        }
        let op = self
            .jobs
            .iter_mut()
            .find(|j| matches!(j.state, Status::Queued(_)) && !j.progress.paused())?;
        let Status::Queued(transfer) = std::mem::replace(&mut op.state, Status::Running) else {
            return None;
        };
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

impl Workspace {
    pub(super) fn destination<'a>(&self, cx: &'a App) -> Option<&'a Location> {
        let source = self.files[&self.active].pane.read(cx);
        if self.solo || !source.has_selection() {
            return None;
        }
        let group = self.layout.neighbor(self.group(self.active))?;
        if self.preview.as_ref().is_some_and(|p| p.target == group) {
            return None;
        }
        let id = self.groups.get(&group)?.active;
        let dest = self.files.get(&id)?.pane.read(cx);
        let folder = dest.folder();
        if !dest.ready() || same_folder(folder, source.folder()) {
            return None;
        }
        Some(folder)
    }

    pub(super) fn copy_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.destination(cx).cloned() else {
            return;
        };
        let pane = self.files[&self.active].pane.read(cx);
        let items = pane.selected_items();
        self.start_transfer(pane.folder().clone(), items, target, false, window, cx);
    }

    pub(super) fn confirmed_transfer(
        &mut self,
        source: Location,
        item: Entry,
        destination: Option<Location>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = destination {
            self.start_transfer(source, vec![item], target, true, window, cx);
            return;
        }

        // A confirmed deletion runs immediately, independently of the copy queue.
        let id = self.transfers.next_id;
        self.transfers.next_id += 1;
        let op = Operation {
            id,
            name: item
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            source: self.describe(&source, cx),
            action: Action::Delete,
            progress: Arc::default(),
            state: Status::Running,
        };
        let job = cx
            .background_spawn(async move { (source.source.remove(&item.path, item.kind), source) });
        op.notify(window, cx);
        self.transfers.jobs.push(op);
        cx.notify();
        cx.spawn_in(window, async move |owner, cx| {
            let (result, source) = job.await;
            let _ = owner.update_in(cx, |w, window, cx| {
                w.finish_transfer(id, result, window, cx);
                w.refresh_location(&source, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn start_transfer(
        &mut self,
        source: Location,
        items: Vec<Entry>,
        target: Location,
        move_file: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() || (move_file && (items.len() != 1 || items[0].kind != Kind::File)) {
            return;
        }
        let name = if items.len() == 1 {
            items[0]
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            format!("{} · {}", label("items"), items.len())
        };
        let source_name = self.describe(&source, cx);
        let target_name = self.describe(&target, cx);
        let progress = Arc::new(CopyProgress::default());
        let id = self.transfers.next_id;
        self.transfers.next_id += 1;
        self.transfers.jobs.push(Operation {
            id,
            name,
            source: source_name,
            action: if move_file {
                Action::Move(target_name)
            } else {
                Action::Copy(target_name)
            },
            progress,
            state: Status::Queued(Transfer {
                source,
                items,
                target,
                move_file,
            }),
        });
        self.schedule_transfers(window, cx);
        if let Some(op) = self.transfers.jobs.last()
            && matches!(op.state, Status::Queued(_))
        {
            op.notify(window, cx);
        }
    }

    fn finish_transfer(
        &mut self,
        id: usize,
        result: io::Result<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(op) = self.transfers.jobs.iter_mut().find(|job| job.id == id) {
            op.finish(result);
            op.notify(window, cx);
        }
    }

    pub(super) fn schedule_transfers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some((id, work, progress)) = self.transfers.next(self.settings.serial) {
            let target = work.target.clone();
            let moved_from = work.move_file.then(|| work.source.clone());
            // A paused or slow network stream must not occupy a GPUI executor thread.
            let (done, receiver) = async_channel::bounded(1);
            let worker = std::thread::Builder::new()
                .name(format!("transfer-{id}"))
                .spawn(move || {
                    let _ = done.send_blocking(work.run(&progress));
                });
            if worker.is_ok()
                && let Some(op) = self.transfers.jobs.iter().find(|job| job.id == id)
            {
                op.notify(window, cx);
            }
            cx.spawn_in(window, async move |owner, cx| {
                let result = match worker {
                    Ok(_) => receiver
                        .recv()
                        .await
                        .unwrap_or_else(|_| Err(std::io::ErrorKind::BrokenPipe.into())),
                    Err(error) => Err(error),
                };
                let _ = owner.update_in(cx, |w, window, cx| {
                    w.finish_transfer(id, result, window, cx);
                    w.refresh_location(&target, cx);
                    if let Some(source) = moved_from {
                        w.refresh_location(&source, cx);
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
            .any(|j| j.transferring() && !j.progress.paused())
        {
            self.transfers.ticker = None;
        } else if self.transfers.ticker.is_none() {
            self.transfers.ticker = Some(cx.spawn(async move |owner, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    if owner.update(cx, |_, cx| cx.notify()).is_err() {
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
            if same_folder(slot.pane.read(cx).folder(), target) {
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
        self.transfers.open = !self.transfers.open;
        self.transfers.selected = None;
        cx.notify();
    }

    pub(super) fn operations_button(&self, cx: &Context<Self>) -> Button {
        let running = self.transfers.jobs.iter().filter(|j| j.running());
        let count = self.transfers.jobs.iter().filter(|j| j.pending()).count();
        let paused = !running.clone().any(|j| !j.progress.paused());
        let value = ratio(running.map(|j| j.progress.bytes()));
        let failed = self
            .transfers
            .jobs
            .iter()
            .any(|j| matches!(j.state, Status::Failed(_)));
        let button = Button::new("operations")
            .small()
            .ghost()
            .selected(self.transfers.open)
            .toggled(self.transfers.open)
            .accessibility_label(label("operations"))
            .tooltip(format!("{}  Ctrl+J", label("operations")))
            .on_click(cx.listener(|w, _, _, cx| w.toggle_transfers(cx)));
        if self.transfers.busy() && paused {
            button
                .icon(assets::IconName::Pause)
                .label(count.to_string())
        } else if count > 0 {
            button
                .child(
                    ProgressCircle::new("combined")
                        .small()
                        .accessibility_label(label("operations"))
                        .loading(value.is_none())
                        .value(value.unwrap_or_default()),
                )
                .label(value.map_or_else(|| count.to_string(), |v| format!("{}%", v as u32)))
        } else {
            button
                .icon(IconName::ArrowDown)
                .label(label("operations"))
                .when(failed, |b| b.label(label("error")))
                .when(!failed && !self.transfers.jobs.is_empty(), |b| {
                    b.label(format!(
                        "{} · {}",
                        label("operations"),
                        self.transfers.jobs.len()
                    ))
                })
        }
    }

    pub(super) fn operations_panel(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.transfers.open {
            return None;
        }
        let jobs = &self.transfers.jobs;
        let entries = jobs.iter().rev().map(|job| {
            let (done, total) = job.progress.bytes();
            let percent = ratio(std::iter::once((done, total)));
            let id = job.id;
            let controllable = job.pending() && !matches!(job.action, Action::Delete);
            let status = match &job.state {
                Status::Running if job.progress.cancelled() => label("cancelling"),
                Status::Running | Status::Queued(_) if job.progress.paused() => {
                    format!("{} · {}", label("paused"), format_size(done, false))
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
                Action::Copy(target) | Action::Move(target) => Some(("to", target)),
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
                        .when(controllable, |d| {
                            let paused = job.progress.paused();
                            d.child(
                                Button::new(("pause", id))
                                    .small()
                                    .ghost()
                                    .label(label(if paused { "resume" } else { "pause" }))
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
                                    .label(label("cancel"))
                                    .disabled(job.progress.cancelled())
                                    .on_click(cx.listener(move |w, _, window, cx| {
                                        if let Some(j) =
                                            w.transfers.jobs.iter_mut().find(|j| j.id == id)
                                        {
                                            j.cancel();
                                            if matches!(j.state, Status::Cancelled) {
                                                j.notify(window, cx);
                                            }
                                        }
                                        w.schedule_transfers(window, cx);
                                    })),
                            )
                        }),
                )
                .children(std::iter::once(("from", &job.source)).chain(target).map(
                    |(key, path)| {
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{} · {path}", label(key)))
                    },
                ))
                .when(job.running(), |d| {
                    d.child(
                        Progress::new(("progress", id))
                            .small()
                            .loading(percent.is_none() && !job.progress.paused())
                            .value(percent.unwrap_or_default()),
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
                .w_96()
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
                        .child(div().flex_1().child(label("operations")))
                        .child(
                            Button::new("clear")
                                .ghost()
                                .small()
                                .disabled(jobs.iter().all(Operation::pending))
                                .label(label("clear"))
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
                                .accessibility_label(label("dismiss"))
                                .on_click(cx.listener(|w, _, _, cx| w.toggle_transfers(cx))),
                        ),
                )
                .child(
                    div()
                        .id("jobs")
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.transfers.scroll)
                        .children(entries)
                        .when(jobs.is_empty(), |d| {
                            d.child(div().p_3().child(label("no_jobs")))
                        }),
                )
                .into_any_element(),
        )
    }

    pub(super) fn dismiss_operations(&mut self) -> bool {
        self.transfers.selected = None;
        std::mem::take(&mut self.transfers.open)
    }
}

fn same_folder(a: &Location, b: &Location) -> bool {
    a.path == b.path && Arc::ptr_eq(&a.source, &b.source)
}

#[cfg(test)]
mod notifications;

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn queue_honors_capacity_pause_cancel_and_order() {
        let mut transfers = Transfers::default();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: ".".into(),
        };
        for id in 0..5 {
            transfers.jobs.push(Operation {
                id,
                name: String::new(),
                source: String::new(),
                action: Action::Copy(String::new()),
                progress: Arc::default(),
                state: Status::Queued(Transfer {
                    source: folder.clone(),
                    items: Vec::new(),
                    target: folder.clone(),
                    move_file: false,
                }),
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
    }
    #[::core::prelude::v1::test]
    fn aggregate_is_weighted_by_bytes() {
        assert_eq!(ratio([(1, Some(1)), (2, Some(9))].into_iter()), Some(30.));
        assert_eq!(ratio([(0, None), (2, Some(9))].into_iter()), None);
        assert_eq!(ratio([(0, Some(0))].into_iter()), None);
    }
}
