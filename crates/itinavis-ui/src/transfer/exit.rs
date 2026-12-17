use super::*;

#[derive(Default, PartialEq, Eq)]
pub(super) enum Exit {
    #[default]
    Idle,
    Confirm,
    Stopping {
        quit: bool,
    },
}

impl Exit {
    pub(super) fn stopping(&self) -> bool {
        matches!(self, Self::Stopping { .. })
    }
}

impl Workspace {
    pub(crate) fn quit_all(cx: &mut App) {
        // Resolve locks and drafts before closing any unguarded windows.
        // A cancelled dialog must leave the other windows alone.
        let mut windows = Self::workspaces(cx)
            .map(|owner| {
                let w = owner.read(cx);
                let blocked = w.transfers.exit != Exit::Idle || w.exit_blocker(cx).is_some();
                (
                    (!blocked, !w.needs_confirmation(cx)),
                    w.handle,
                    owner.downgrade(),
                )
            })
            .collect::<Vec<_>>();
        windows.sort_by_key(|(order, _, _)| *order);
        for (_, handle, owner) in windows {
            let result = handle.update(cx, |_, win, cx| {
                if owner
                    .update(cx, |w, cx| w.request_close(true, win, cx))
                    .unwrap_or(true)
                {
                    win.remove_window();
                    true
                } else {
                    win.activate_window();
                    false
                }
            });
            if matches!(result, Ok(false)) {
                break;
            }
        }
    }

    fn exit_blocker(&self, cx: &App) -> Option<&'static str> {
        if self.files.keys().any(|id| self.locked(*id, cx)) {
            return Some("terminal.lock.locked");
        }
        if self.files.values().any(|s| s.pane.read(cx).renaming(cx))
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.read(cx).busy)
        {
            return Some("status.working");
        }
        None
    }

    fn needs_confirmation(&self, cx: &App) -> bool {
        self.transfers.busy()
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| !editor.read(cx).dirty_names(cx).is_empty())
            || self.files.values().any(|slot| {
                slot.session.is_some() || slot.shell.as_ref().is_some_and(|s| s.read(cx).running())
            })
    }

    pub(crate) fn request_exit(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        self.request_close(false, win, cx)
    }

    fn request_close(&mut self, quit: bool, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(reason) = self.exit_blocker(cx) {
            self.notice = Some(label(reason));
            cx.notify();
            return false;
        }
        if self.transfers.exit != Exit::Idle {
            return false;
        }
        if !self.needs_confirmation(cx) {
            self.finish_window(win, cx);
            return true;
        }
        self.transfers.exit = Exit::Confirm;
        let owner = cx.weak_entity();
        win.open_dialog(cx, move |dialog, win, cx| {
            let Some(workspace) = owner.upgrade() else {
                return dialog;
            };
            let w = workspace.read(cx);
            let dialog = dialog
                .centered()
                .width((win.rem_size() * 40.).min(win.viewport_size().width - px(32.)))
                .overlay_closable(false)
                .on_ok(|_, _, _| false)
                .title(label("transfer.exit.title"));
            if w.transfers.exit.stopping() {
                return dialog
                    .keyboard(false)
                    .close_button(false)
                    .child(label("transfer.exit.wait"));
            }
            let mut seen = std::collections::HashSet::new();
            let sessions = w
                .files
                .values()
                .filter_map(|s| s.session.as_ref())
                .filter(|s| seen.insert(Arc::as_ptr(s)))
                .map(|s| s.title.as_str())
                .chain(
                    w.files
                        .values()
                        .filter(|s| s.session.is_none())
                        .filter_map(|s| s.shell.as_ref())
                        .filter(|s| s.read(cx).running())
                        .map(|s| s.read(cx).title.as_str()),
                )
                .collect::<Vec<_>>();
            let busy = w.transfers.busy();
            let drafts = w
                .editor
                .as_ref()
                .map(|editor| editor.read(cx).dirty_names(cx))
                .unwrap_or_default();
            let jobs = w.transfers.jobs.iter().filter(|j| j.pending()).map(|j| {
                let status = if j.progress.paused() {
                    label("status.paused")
                } else {
                    j.summary()
                };
                div().child(format!("{} · {status}", j.title()))
            });
            let cancel = owner.clone();
            let dismiss = owner.clone();
            let review = owner.clone();
            let confirm = owner.clone();
            dialog
                .child(
                    div()
                        .id("exit-summary")
                        .max_h(rems(12.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .text_sm()
                        .when(!drafts.is_empty(), |d| {
                            d.child(label("editor.dirty")).child(drafts.join("\n"))
                        })
                        .when(!sessions.is_empty(), |d| {
                            d.child(label("transfer.exit.sessions"))
                                .child(sessions.join("\n"))
                        })
                        .when(busy, |d| {
                            d.child(label("transfer.exit.jobs")).children(jobs)
                        }),
                )
                .on_close(move |_, _, cx| {
                    let _ = dismiss.update(cx, |w, _| w.transfers.exit = Exit::Idle);
                })
                .footer(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("exit-cancel")
                                .label(label("common.cancel"))
                                .on_click(move |_, win, cx| {
                                    let _ = cancel.update(cx, |w, _| w.transfers.exit = Exit::Idle);
                                    win.close_dialog(cx);
                                }),
                        )
                        .when(busy, |d| {
                            d.child(
                                Button::new("exit-review")
                                    .label(label("transfer.exit.review"))
                                    .on_click(move |_, win, cx| {
                                        win.close_dialog(cx);
                                        let _ = review
                                            .update(cx, |w, cx| w.review_before_exit(win, cx));
                                    }),
                            )
                        })
                        .child(
                            Button::new("exit-confirm")
                                .danger()
                                .label(label(if busy {
                                    "transfer.exit.stop"
                                } else {
                                    "transfer.exit.confirm"
                                }))
                                .on_click(move |_, win, cx| {
                                    let _ =
                                        confirm.update(cx, |w, cx| w.stop_and_exit(quit, win, cx));
                                }),
                        ),
                )
        });
        false
    }

    fn review_before_exit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.transfers.exit = Exit::Idle;
        if let Some(dialog) = self.transfers.decision.take() {
            win.close_dialog_by_id(dialog, cx);
        }
        self.transfers.open = true;
        if let Some(job) = self
            .transfers
            .jobs
            .iter()
            .filter(|j| j.pending())
            .min_by_key(|j| (!j.progress.waiting(), !j.progress.paused()))
        {
            self.transfers.reveal(job.id);
        }
        cx.notify();
    }

    fn stop_and_exit(&mut self, quit: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.exit_blocker(cx).is_some() {
            return;
        }
        self.transfers.exit = Exit::Stopping { quit };
        self.transfers.ticker = None;
        for job in self.transfers.jobs.iter_mut().filter(|j| j.pending()) {
            job.cancel();
            if matches!(job.state, Status::Cancelled) {
                self.transfers.recovery.retire(job, cx);
            }
            win.remove_notification1::<Operation>(job.id, cx);
        }
        self.close_when_idle(win, cx);
    }

    pub(super) fn close_when_idle(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.transfers.busy() {
            win.refresh();
        } else {
            self.finish_window(win, cx);
            win.remove_window();
            if matches!(self.transfers.exit, Exit::Stopping { quit: true }) {
                cx.defer(Self::quit_all);
            }
        }
    }

    fn finish_window(&mut self, win: &Window, cx: &mut Context<Self>) {
        // Closing immediately after a move or maximize can precede the
        // debounced bounds notification. Keep the last valid position if minimized.
        if let Some(placement) = crate::tabs::WindowPlacement::capture(win, cx) {
            self.placement = Some(placement);
        }
        self.finish_layout(cx);
    }
}
