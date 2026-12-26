//! Deferred local copy recovery. A process holding a ticket's lease is the only
//! owner allowed to run or forget it. Startup does no source/destination I/O.
mod ticket;
use super::*;
use std::collections::BTreeSet;
pub(super) use ticket::Ticket;

#[derive(Default)]
pub(super) struct Recovery {
    busy: BTreeSet<usize>,
    pub(super) preparing: BTreeMap<usize, async_channel::Receiver<()>>,
    waiting: BTreeMap<usize, Arc<Ticket>>,
    active: BTreeMap<usize, Arc<Ticket>>,
    error: Option<String>,
}

impl Recovery {
    pub(super) fn row_count(&self) -> usize {
        self.waiting.len() + usize::from(self.error.is_some())
    }

    pub(super) fn empty(&self) -> bool {
        self.waiting.is_empty() && self.error.is_none()
    }
    fn attach(&mut self, id: usize, progress: &CopyProgress, ticket: Arc<Ticket>) {
        if let Err(e) = progress.track_local_copy(ticket.clone()) {
            self.error = Some(e.to_string());
            return;
        }
        self.active.insert(id, ticket);
    }
    pub(super) fn retire(&mut self, op: &Operation, cx: &mut Context<Workspace>) {
        let Some(ticket) = self.active.remove(&op.id) else {
            return;
        };
        if matches!(op.state, Status::Failed(_)) {
            self.waiting.insert(op.id, ticket);
            return;
        }
        let task = cx.background_spawn(async move { ticket.forget() });
        cx.spawn(async move |entity, cx| {
            if let Err(e) = task.await {
                let _ = entity.update(cx, |w, cx| {
                    w.transfers.recovery.error = Some(e.to_string());
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

impl Workspace {
    pub(crate) fn load_recovery(&mut self, cx: &mut Context<Self>) {
        let root = settings::config_file("copy-queue");
        let task = cx.background_spawn(async move { Ticket::scan(&root?) });
        cx.spawn(async move |owner, cx| {
            let result = task.await;
            let _ = owner.update(cx, |w, cx| {
                let tx = &mut w.transfers;
                match result {
                    Ok((list, invalid)) => {
                        for ticket in list {
                            tx.recovery.waiting.insert(tx.next_id, ticket);
                            tx.next_id += 1;
                            tx.show_operations_panel = true;
                        }
                        if invalid > 0 {
                            tx.recovery.error = Some(format!(
                                "{} · {invalid}",
                                label("transfer.recovery.invalid")
                            ));
                        }
                    }
                    Err(e) => tx.recovery.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn prepare_recovery(
        &mut self,
        id: usize,
        work: &Transfer,
        progress: &Arc<CopyProgress>,
        ticket: Option<Arc<Ticket>>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ticket) = ticket {
            self.transfers.recovery.attach(id, progress, ticket);
            return;
        }
        if !Ticket::eligible(work) {
            return;
        }
        let (ready, prepared) = async_channel::bounded(1);
        self.transfers.recovery.preparing.insert(id, prepared);
        let work = work.clone();
        let root = settings::config_file("copy-queue");
        let progress = progress.clone();
        let task = cx.background_spawn(async move { Ticket::create(&root?, &work) });
        cx.spawn_in(win, async move |owner, cx| {
            let result = task.await;
            if progress.cancelled() {
                if let Ok(ticket) = result {
                    cx.background_executor()
                        .spawn(async move {
                            let _ = ticket.forget();
                        })
                        .await;
                }
                let _ = owner.update_in(cx, |w, win, cx| {
                    w.transfers.recovery.preparing.remove(&id);
                    w.schedule_transfers(win, cx);
                });
                return;
            }
            let _ = owner.update_in(cx, |w, win, cx| {
                let recovery = &mut w.transfers.recovery;
                recovery.preparing.remove(&id);
                match result {
                    Ok(ticket) => recovery.attach(id, &progress, Arc::new(ticket)),
                    Err(e) => {
                        recovery.error =
                            Some(format!("{} · {e}", label("transfer.recovery.unavailable")))
                    }
                }
                let _ = ready.try_send(());
                w.schedule_transfers(win, cx);
            });
        })
        .detach();
    }

    fn recover(&mut self, id: usize, forget: bool, win: &mut Window, cx: &mut Context<Self>) {
        let recovery = &mut self.transfers.recovery;
        let Some(ticket) = recovery.waiting.get(&id).cloned() else {
            return;
        };
        if !recovery.busy.insert(id) {
            return;
        }
        recovery.error = None;
        let task = cx.background_spawn(async move {
            if forget {
                ticket.forget().map(|()| None)
            } else {
                ticket.resume().map(Some)
            }
        });
        cx.spawn_in(win, async move |owner, cx| {
            let result = task.await;
            let _ = owner.update_in(cx, |w, win, cx| {
                let recovery = &mut w.transfers.recovery;
                recovery.busy.remove(&id);
                match result {
                    Ok(work) => {
                        let ticket = recovery.waiting.remove(&id);
                        if let Some(work) = work {
                            w.enqueue_copy(work, ticket, win, cx);
                        }
                    }
                    Err(e) => {
                        recovery.error = Some(format!("{} · {e}", label("transfer.recovery.error")))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn recovery_rows(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let recovery = &self.transfers.recovery;
        let mut rows = Vec::new();
        if let Some(msg) = &recovery.error {
            rows.push(
                div()
                    .px_3()
                    .text_color(cx.theme().danger)
                    .child(msg.clone())
                    .into_any_element(),
            );
        }
        for (&id, ticket) in &recovery.waiting {
            let busy = recovery.busy.contains(&id);
            let button = |key: &'static str| {
                Button::new((key, id))
                    .small()
                    .label(label(key))
                    .disabled(busy)
            };
            rows.push(
                div()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(ticket.summary())
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("transfer.recovery.hint")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(button("transfer.recovery.now").primary().on_click(
                                cx.listener(move |w, _, win, cx| w.recover(id, false, win, cx)),
                            ))
                            .child(
                                button("transfer.recovery.later")
                                    .on_click(cx.listener(|w, _, _, cx| w.toggle_transfers(cx))),
                            )
                            .child(button("transfer.recovery.forget").ghost().on_click(
                                cx.listener(move |w, _, win, cx| w.recover(id, true, win, cx)),
                            )),
                    )
                    .when(busy, |view| view.child(label("status.loading")))
                    .into_any_element(),
            );
        }
        rows
    }
}
