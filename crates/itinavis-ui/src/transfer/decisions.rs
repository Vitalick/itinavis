use super::*;
use crate::controls::Checkbox;
use gpui_kit::component::tooltip::Tooltip;
use itinavis_files::{
    child_path,
    transfer::{Answer, Decision, Issue, Question},
};
use std::path::Path;

fn version(entry: &Entry) -> String {
    let size = entry
        .size
        .map_or_else(|| label("transfer.queue.unknown"), |n| format_size(n, true));
    let time = entry.metadata.modified.map_or_else(
        || label("transfer.queue.unknown"),
        |time| {
            chrono::DateTime::<chrono::Utc>::from(time)
                .format("%Y-%m-%d %H:%M:%S UTC")
                .to_string()
        },
    );
    format!("{size} · {time}")
}

struct TransferDecisionPrompt {
    route: String,
    remote: bool,
    owner: WeakEntity<Workspace>,
    progress: Arc<CopyProgress>,
    question: Question,
    name: Entity<InputState>,
    folder: Entity<InputState>,
    all: bool,
    invalid: bool,
}

impl TransferDecisionPrompt {
    fn choose(&mut self, choice: Decision, win: &mut Window, cx: &mut Context<Self>) {
        let choice = match choice {
            Decision::Rename(_) => {
                let name = self.name.read(cx).value();
                if child_path(Path::new(""), name.as_str().as_ref()).is_err() {
                    self.invalid = true;
                    cx.notify();
                    return;
                }
                Decision::Rename(name.to_string())
            }
            Decision::Redirect(_) => {
                let path = PathBuf::from(self.folder.read(cx).value().as_str());
                if !(if self.remote {
                    path.has_root()
                } else {
                    path.is_absolute()
                }) || path
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir))
                {
                    self.invalid = true;
                    cx.notify();
                    return;
                }
                Decision::Redirect(path)
            }
            other => other,
        };
        let answer = Answer {
            decision: choice,
            all: self.all,
        };
        self.progress.answer(self.question.id, answer);
        win.close_dialog(cx);
        let _ = self.owner.update(cx, |w, cx| w.schedule_transfers(win, cx));
    }

    fn button(&self, key: &'static str, decision: Decision, cx: &Context<Self>) -> Button {
        Button::new(key)
            .label(label(key))
            .on_click(cx.listener(move |form, _, win, cx| form.choose(decision.clone(), win, cx)))
    }
}

impl Render for TransferDecisionPrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let q = &self.question;
        let reason = match q.issue {
            Issue::SameItem => "transfer.conflict.same_item",
            Issue::File => "transfer.conflict.file_conflict",
            Issue::Folder => "transfer.conflict.folder_conflict",
            Issue::DifferentKinds => "transfer.conflict.different",
            Issue::RemoveAfterCopy(_) => "transfer.conflict.kept",
            Issue::Failure(_) => "transfer.conflict.problem",
        };
        let skip = if matches!(q.issue, Issue::RemoveAfterCopy(_)) {
            "transfer.conflict.keep_source"
        } else {
            "transfer.conflict.skip"
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_sm()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(label(reason)))
            .when(q.issue != Issue::SameItem, |d| d.child(self.route.clone()))
            .when(!q.detail.is_empty(), |d| {
                d.child(div().text_color(cx.theme().danger).child(q.detail.clone()))
            })
            .child(format!(
                "{} · {}",
                label("transfer.from"),
                q.item.path.display()
            ))
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(version(&q.item)),
            )
            .when_some(
                q.target.as_ref().filter(|_| q.issue != Issue::SameItem),
                |d, path| d.child(format!("{} · {}", label("transfer.to"), path.display())),
            )
            .when_some(q.existing.as_ref(), |d, item| {
                d.child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(version(item)),
                )
            })
            .child(
                Checkbox::new("transfer.conflict.all")
                    .label(label("transfer.conflict.all"))
                    .checked(self.all)
                    .on_change(cx.listener(|form, checked, _, cx| {
                        form.all = *checked;
                        cx.notify();
                    })),
            )
            .child(
                div().flex().flex_wrap().gap_2().children(
                    [
                        ("transfer.recovery.retry", Decision::Retry),
                        (skip, Decision::Skip),
                        ("transfer.conflict.merge", Decision::Merge),
                        ("common.resume", Decision::Resume),
                        ("transfer.conflict.replace", Decision::Replace),
                        ("transfer.conflict.newer", Decision::Newer),
                        ("transfer.conflict.both", Decision::KeepBoth),
                    ]
                    .into_iter()
                    .filter(|(_, choice)| q.allows(choice))
                    .map(|(key, choice)| self.button(key, choice, cx)),
                ),
            )
            .when(q.allows(&Decision::Rename(String::new())), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div().min_w_0().flex_1().child(
                                Input::new(&self.name)
                                    .id("tx-other-name")
                                    .aria_label(label("files.new_name")),
                            ),
                        )
                        .child(self.button(
                            "transfer.conflict.rename",
                            Decision::Rename(String::new()),
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div().min_w_0().flex_1().child(
                                Input::new(&self.folder)
                                    .id("tx-other-folder")
                                    .aria_label(label("transfer.conflict.other_folder")),
                            ),
                        )
                        .child(self.button(
                            "transfer.conflict.redirect",
                            Decision::Redirect(PathBuf::new()),
                            cx,
                        )),
                )
            })
            .when(self.invalid, |d| {
                d.child(
                    div()
                        .text_color(cx.theme().danger)
                        .child(label("files.invalid_path")),
                )
            })
            .child(div().flex().justify_end().child(self.button(
                "transfer.queue.cancel_job",
                Decision::Cancel,
                cx,
            )))
    }
}

impl Workspace {
    pub(super) fn resolve(&mut self, id: usize, win: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.transfers.jobs.iter().find(|job| job.id == id) else {
            return;
        };
        let progress = job.progress.clone();
        let Some(question) = progress.question() else {
            return;
        };
        let owner = cx.weak_entity();
        let name = cx.new(|cx| InputState::new(win, cx).placeholder(label("files.new_name")));
        let folder = cx.new(|cx| {
            InputState::new(win, cx).placeholder(label("transfer.conflict.other_folder"))
        });
        let prompt = cx.new(|_| TransferDecisionPrompt {
            remote: job
                .endpoints
                .last()
                .and_then(Weak::upgrade)
                .is_some_and(|source| source.is_remote()),
            route: match &job.action {
                Action::Copy(target) | Action::Move(target) | Action::Sync(target) => format!(
                    "{} · {} · {} · {}",
                    label("transfer.from"),
                    job.source,
                    label("transfer.to"),
                    target
                ),
                Action::Delete => job.source.clone(),
            },
            owner,
            progress,
            question,
            name,
            folder,
            all: false,
            invalid: false,
        });
        let title = format!(
            "{} · {}",
            job.title(),
            label("transfer.conflict.need_choice")
        );
        let dialog = win.open_dialog(cx, move |dialog, win, _| {
            dialog
                .width(win.rem_size() * 46.)
                .centered()
                .overlay_closable(false)
                .title(title.clone())
                .child(prompt.clone())
                .on_ok(|_, _, _| false)
        });
        self.transfers.decision = Some(dialog);
    }

    pub(super) fn transfer_log(&self, id: usize, win: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.transfers.jobs.iter().find(|job| job.id == id) else {
            return;
        };
        let title = job.title();
        let summary = match &job.state {
            Status::Skipped(error) | Status::Failed(error) => {
                format!("{} · {error}", job.summary())
            }
            _ => job.summary(),
        };
        let progress = job.progress.clone();
        win.open_dialog(cx, move |dialog, win, _| {
            let progress = progress.clone();
            let count = progress.log_count();
            let height =
                (win.rem_size() * 5. * count.min(8) as f32).min(win.viewport_size().height * 0.6);
            dialog
                .width(win.rem_size() * 52.)
                .centered()
                .title(title.clone())
                .child(
                    div()
                        .id("tx-log-title")
                        .test_support()
                        .child(summary.clone()),
                )
                .child(
                    uniform_list("tx-log-items", count, move |range, _, cx| {
                        let start = range.start;
                        progress
                            .log_entries(range)
                            .into_iter()
                            .enumerate()
                            .map(|(index, record)| {
                                let key = match record.outcome {
                                    Outcome::Completed => "status.complete",
                                    Outcome::Cancelled => "status.cancelled",
                                    Outcome::Retried => "transfer.recovery.retried",
                                    Outcome::Skipped => "transfer.queue.skipped",
                                    Outcome::Failed => "status.error",
                                    Outcome::KeptSource => "transfer.recovery.original",
                                };
                                let mut lines =
                                    vec![format!("{} · {}", label(key), record.path.display())];
                                if let Some(path) = record.target {
                                    lines.push(format!(
                                        "{} · {}",
                                        label("transfer.to"),
                                        path.display()
                                    ));
                                }
                                if !record.detail.is_empty() {
                                    lines.push(record.detail);
                                }
                                let full = lines.join("\n");
                                div()
                                    .id(("tx-log-item", start + index))
                                    .text_sm()
                                    .h(rems(5.))
                                    .flex()
                                    .flex_col()
                                    .justify_center()
                                    .border_b_1()
                                    .border_color(cx.theme().border)
                                    .when(
                                        matches!(
                                            record.outcome,
                                            Outcome::KeptSource | Outcome::Failed
                                        ),
                                        |d| d.text_color(cx.theme().danger),
                                    )
                                    .children(
                                        lines.into_iter().map(|line| div().truncate().child(line)),
                                    )
                                    .tooltip(move |win, cx| {
                                        Tooltip::new(full.clone()).build(win, cx)
                                    })
                            })
                            .collect::<Vec<_>>()
                    })
                    .h(height),
                )
        });
    }
}
