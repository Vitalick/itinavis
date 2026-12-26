//! The preview owns immutable endpoints. Only a reviewed plan enters Ctrl+J.
use super::*;
use crate::controls::{Checkbox, Radio, RadioGroup};
use gpui_kit::component::tooltip::Tooltip;
use itinavis_cli::{Change, Mode, Plan, Reason, Side, SyncOptions};

struct SyncForm {
    owner: WeakEntity<Workspace>,
    roots: [Location; 2],
    titles: [String; 2],
    include: Entity<InputState>,
    exclude: Entity<InputState>,
    options: SyncOptions,
    progress: Arc<CopyProgress>,
    busy: bool,
    plan: Option<Arc<Plan>>,
    error: Option<String>,
    confirmed: bool,
}
impl Drop for SyncForm {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

impl Workspace {
    pub(crate) fn sync_pair(&self, cx: &App) -> Option<[Location; 2]> {
        if self.solo || self.expanded || self.files[&self.active].terminal_tab {
            return None;
        }
        let group = self.layout.neighbor(self.group(self.active))?;
        if self.preview.as_ref().is_some_and(|p| p.target == group) {
            return None;
        }
        let slot = self.files.get(&self.groups.get(&group)?.active)?;
        let a = self.active_pane(cx);
        let b = slot.pane.read(cx);
        if slot.terminal_tab || !a.ready() || !b.ready() || same_folder(a.folder(), b.folder()) {
            return None;
        }
        Some([a.folder().clone(), b.folder().clone()])
    }

    pub(crate) fn sync_dialog(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(roots) = self.sync_pair(cx) else {
            return;
        };
        let titles = roots.each_ref().map(|root| self.describe(root, cx));
        let owner = cx.weak_entity();
        let form = cx.new(|cx: &mut Context<SyncForm>| {
            let include =
                cx.new(|cx| InputState::new(win, cx).placeholder(label("transfer.include")));
            let exclude =
                cx.new(|cx| InputState::new(win, cx).placeholder(label("transfer.exclude")));
            for field in [&include, &exclude] {
                cx.subscribe(field, |form, _, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        form.reset(cx);
                    }
                })
                .detach();
            }
            SyncForm {
                owner,
                roots,
                titles,
                include,
                exclude,
                options: SyncOptions::default(),
                plan: None,
                error: None,
                progress: Arc::default(),
                busy: false,
                confirmed: false,
            }
        });
        win.open_dialog(cx, move |dialog, win, _| {
            dialog
                .width(win.rem_size() * 58.)
                .title(label("sync.title"))
                .child(form.clone())
        });
    }

    pub(super) fn enqueue_sync(
        &mut self,
        plan: Arc<Plan>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.transfers.next_id;
        self.transfers.next_id += 1;
        let progress = self.transfer_progress(cx);
        plan.prepare_progress(&progress);
        let [a, b] = plan.roots();
        self.transfers.jobs.push(Operation {
            id,
            priority: Priority::Normal,
            rank: id,
            name: format!("{} · {}", label("status.items"), plan.rows().len()),
            source: self.describe(a, cx),
            action: Action::Sync(self.describe(b, cx)),
            endpoints: vec![Arc::downgrade(&a.source), Arc::downgrade(&b.source)],
            progress,
            state: Status::Queued(Work::Sync(plan)),
            started: None,
            last_question: None,
            prompt_conflicts: false,
        });
        self.transfers.reveal(id);
        self.schedule_transfers(win, cx);
        cx.notify();
    }
}

fn action_label(action: Change) -> String {
    use Change::*;
    label(match action {
        CreateLeft => "sync.changes.mkdir_a",
        CreateRight => "sync.changes.mkdir_b",
        CopyLeft => "sync.changes.copy_a",
        CopyRight => "sync.changes.copy_b",
        ReplaceLeft => "sync.changes.replace_a",
        ReplaceRight => "sync.changes.replace_b",
        DeleteLeft => "sync.changes.delete_a",
        DeleteRight => "sync.changes.delete_b",
        Conflict => "sync.conflicts.conflict",
    })
}

fn reason_label(reason: Reason) -> String {
    use Reason::*;
    label(match reason {
        OnlyLeft => "sync.changes.only_a",
        OnlyRight => "sync.changes.only_b",
        NewerLeft => "sync.changes.newer_a",
        NewerRight => "sync.changes.newer_b",
        TypeMismatch => "sync.changes.types",
        Ambiguous => "sync.changes.ambiguous",
        PreferredLeft => "sync.conflicts.prefer_a",
        PreferredRight => "sync.conflicts.prefer_b",
    })
}

impl SyncForm {
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.progress.cancel();
        self.busy = false;
        self.confirmed = false;
        self.error = None;
        self.plan = None;
        self.options.prefer.clear();
        self.options.omit.clear();
        cx.notify();
    }

    fn compare(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.progress = Arc::default();
        self.plan = None;
        self.busy = true;
        self.error = None;
        self.confirmed = false;
        self.options.include = self.include.read(cx).value().to_string();
        self.options.exclude = self.exclude.read(cx).value().to_string();
        let options = self.options.clone();
        let [a, b] = self.roots.clone();
        let scan = self.progress.clone();
        let task = cx.background_spawn(async move { itinavis_cli::compare(a, b, options, &scan) });
        let current = self.progress.clone();
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |form, cx| {
                if !Arc::ptr_eq(&form.progress, &current) || current.cancelled() {
                    return;
                }
                form.busy = false;
                match result {
                    Ok(plan) => form.plan = Some(Arc::new(plan)),
                    Err(err) => {
                        form.error =
                            Some(format!("{} · {err}", label("sync.conflicts.read_failed")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn submit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = self.plan.clone() else {
            return;
        };
        if plan.has_conflicts()
            || plan.read_only_target()
            || plan.rows().is_empty()
            || (!self.confirmed && dangerous(&plan))
        {
            return;
        }
        let queued = self
            .owner
            .update(cx, |w, cx| {
                if w.transfers.exit.stopping()
                    || w.sync_pair(cx).is_none_or(|current| {
                        !current
                            .iter()
                            .zip(plan.roots())
                            .all(|(a, b)| same_folder(a, b))
                    })
                {
                    return false;
                }
                w.enqueue_sync(plan, win, cx);
                true
            })
            .unwrap_or(false);
        if queued {
            self.plan = None;
            win.close_dialog(cx);
        } else {
            self.error = Some(label("sync.needs_pair"));
            cx.notify();
        }
    }

    fn row(&self, index: usize, row: &itinavis_cli::Row, cx: &Context<Self>) -> Div {
        let full = row.path.display().to_string();
        let action = action_label(row.action);
        let reason = reason_label(row.reason);
        let tip = format!("{full} · {action} · {reason}");
        let mut line = div()
            .flex()
            .items_center()
            .h_8()
            .gap_1()
            .px_1()
            .child(
                div()
                    .id(("sync-path", index))
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(full)
                    .tooltip(move |win, cx| Tooltip::new(tip.clone()).build(win, cx)),
            )
            .child(div().w(rems(9.)).truncate().child(reason))
            .child(
                div()
                    .w(rems(9.))
                    .truncate()
                    .when(row.action.deletes() || row.action.replaces(), |d| {
                        d.text_color(cx.theme().danger)
                    })
                    .child(action),
            )
            .child(div().w_20().text_right().truncate().child(if row.folder {
                String::new()
            } else {
                format_size(row.bytes, false)
            }));
        let change = |id: &'static str, text: &'static str, side: Option<Side>| {
            let path = row.path.clone();
            Button::new((id, index))
                .small()
                .ghost()
                .label(label(text))
                .accessibility_label(format!("{} · {}", label(text), row.path.display()))
                .on_click(cx.listener(move |form, _, _, cx| {
                    if let Some(side) = side {
                        form.options.prefer.insert(path.clone(), side);
                    } else {
                        form.options.omit.insert(path.clone());
                    }
                    form.compare(cx);
                }))
        };
        if row.reason != Reason::TypeMismatch
            && (row.action == Change::Conflict || row.action.replaces())
        {
            line = line
                .child(change(
                    "sync-take-a",
                    "sync.conflicts.use_a",
                    Some(Side::Left),
                ))
                .child(change(
                    "sync-take-b",
                    "sync.conflicts.use_b",
                    Some(Side::Right),
                ));
        }
        line.child(change("sync-skip", "sync.conflicts.skip", None))
    }
}

fn dangerous(plan: &Plan) -> bool {
    plan.rows()
        .iter()
        .any(|r| r.action.deletes() || r.action.replaces())
}

impl Render for SyncForm {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let modes = [
            Mode::Push,
            Mode::Pull,
            Mode::Both,
            Mode::Mirror,
            Mode::MirrorPull,
        ];
        let danger = self.plan.as_deref().is_some_and(dangerous);
        let ready =
            self.plan.as_ref().is_some_and(|p| {
                !p.rows().is_empty() && !p.has_conflicts() && !p.read_only_target()
            }) && (!danger || self.confirmed);
        let height = (win.viewport_size().height / win.rem_size() - 21.).clamp(4., 17.);
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(format!("A · {}", self.titles[0]))
            .child(format!("B · {}", self.titles[1]))
            .child(
                RadioGroup::horizontal("sync-mode")
                    .selected_index(modes.iter().position(|m| *m == self.options.mode))
                    .children(
                        [
                            "sync.push",
                            "sync.pull",
                            "sync.both",
                            "sync.mirror",
                            "sync.mirror_pull",
                        ]
                        .map(|key| Radio::new(key).label(label(key))),
                    )
                    .on_change(cx.listener(move |form, ix, _, cx| {
                        form.options.mode = modes[*ix];
                        form.reset(cx);
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Input::new(&self.include)
                            .cleanable(true)
                            .id("sync-include")
                            .aria_label(label("transfer.include")),
                    )
                    .child(
                        Input::new(&self.exclude)
                            .cleanable(true)
                            .id("sync-exclude")
                            .aria_label(label("transfer.exclude")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        Checkbox::new("sync-checksum")
                            .label(label("sync.checksum"))
                            .checked(self.options.checksum)
                            .on_change(cx.listener(|form, on: &bool, _, cx| {
                                form.options.checksum = *on;
                                form.reset(cx);
                            })),
                    )
                    .child(
                        Checkbox::new("sync-hidden")
                            .label(label("sync.hidden"))
                            .checked(self.options.include_hidden)
                            .on_change(cx.listener(|form, on: &bool, _, cx| {
                                form.options.include_hidden = *on;
                                form.reset(cx);
                            })),
                    )
                    .child(
                        Checkbox::new("sync-depth")
                            .label(label("sync.deep"))
                            .checked(self.options.depth.is_none())
                            .on_change(cx.listener(|form, on: &bool, _, cx| {
                                form.options.depth = (!*on).then_some(1);
                                form.reset(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("sync.hint")),
            );
        if self.busy {
            body = body.child(label("transfer.queue.scanning"));
        }
        if let Some(plan) = &self.plan {
            let count = plan.rows().len();
            if count == 0 {
                body = body.child(label("sync.empty"));
            } else {
                body = body
                    .child(format!(
                        "{} {count} · {}",
                        label("transfer.queue.total"),
                        format_size(plan.bytes(), false)
                    ))
                    .child(
                        uniform_list(
                            "sync-rows",
                            count,
                            cx.processor(|form, range: std::ops::Range<usize>, _, cx| {
                                let Some(plan) = &form.plan else {
                                    return vec![];
                                };
                                range
                                    .map(|index| form.row(index, &plan.rows()[index], cx))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .h(rems((count as f32 * 2.).min(height)))
                        .bg(cx.theme().muted),
                    );
                if plan.read_only_target() {
                    body = body.child(
                        div()
                            .text_color(cx.theme().danger)
                            .child(label("sync.conflicts.read_only")),
                    );
                }
                if plan.has_conflicts() {
                    body = body.child(
                        div()
                            .text_color(cx.theme().danger)
                            .child(label("sync.conflicts.unresolved")),
                    )
                }
                if danger {
                    body = body.child(
                        Checkbox::new("sync-approve")
                            .label(label("sync.approve"))
                            .checked(self.confirmed)
                            .on_change(cx.listener(|form, on: &bool, _, cx| {
                                form.confirmed = *on;
                                cx.notify();
                            })),
                    );
                }
            }
        }
        body.when_some(self.error.clone(), |d, error| {
            d.child(div().text_color(cx.theme().danger).child(error))
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("sync-compare")
                        .label(label("sync.compare"))
                        .disabled(self.busy)
                        .on_click(cx.listener(|form, _, _, cx| {
                            form.reset(cx);
                            form.compare(cx);
                        })),
                )
                .child(div().flex_1())
                .child(
                    Button::new("sync-close")
                        .label(label("common.cancel"))
                        .on_click(|_, win, cx| win.close_dialog(cx)),
                )
                .child(
                    Button::new("sync-apply")
                        .label(label("sync.apply"))
                        .disabled(!ready)
                        .when(danger, |b| b.danger())
                        .on_click(cx.listener(|form, _, win, cx| form.submit(win, cx))),
                ),
        )
    }
}
