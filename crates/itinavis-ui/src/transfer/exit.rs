use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Window,
    LastWindow,
    Quit,
}

impl Scope {
    fn prompt_enabled(self, settings: &Settings) -> bool {
        match self {
            Self::Window => settings.confirm_close_window,
            Self::LastWindow | Self::Quit => settings.confirm_quit,
        }
    }

    fn targets(self, owner: &Entity<Workspace>, cx: &App) -> Vec<Entity<Workspace>> {
        match self {
            Self::Window | Self::LastWindow => vec![owner.clone()],
            Self::Quit => Workspace::open_workspaces(cx),
        }
    }
}

#[derive(Default, PartialEq, Eq)]
pub(super) enum Exit {
    #[default]
    Idle,
    Confirm(Scope),
    Stopping,
}

impl Exit {
    pub(super) fn stopping(&self) -> bool {
        matches!(self, Self::Stopping)
    }
}

#[derive(Default, PartialEq, Eq)]
struct ExitSummary {
    drafts: Vec<String>,
    sessions: Vec<String>,
    jobs: Vec<(AnyWindowHandle, usize)>,
}

impl ExitSummary {
    fn collect(windows: &[Entity<Workspace>], cx: &App) -> Self {
        let mut summary = Self::default();
        let mut seen = std::collections::HashSet::new();
        for owner in windows {
            let w = owner.read(cx);
            if let Some(editor) = &w.editor {
                summary.drafts.extend(editor.read(cx).dirty_names(cx));
            }
            for slot in w.files.values() {
                if let Some(session) = &slot.session {
                    if seen.insert(Arc::as_ptr(session)) {
                        summary.sessions.push(session.title.clone());
                    }
                } else if let Some(shell) = &slot.shell
                    && shell.read(cx).running()
                {
                    summary.sessions.push(shell.read(cx).title.clone());
                }
            }
            summary.jobs.extend(
                w.transfers
                    .jobs
                    .iter()
                    .filter(|j| j.pending())
                    .map(|j| (w.handle, j.id)),
            );
        }
        summary
    }
}

impl Workspace {
    pub(crate) fn ready_for_update(cx: &App) -> bool {
        Self::open_workspaces(cx).iter().all(|owner| {
            let workspace = owner.read(cx);
            workspace.transfers.exit == Exit::Idle
                && workspace.exit_blocker(cx).is_none()
                && !workspace.needs_confirmation(Scope::Quit, cx)
        })
    }

    fn open_workspaces(cx: &App) -> Vec<Entity<Self>> {
        let open = cx.windows();
        Self::workspaces(cx)
            .filter(|owner| open.contains(&owner.read(cx).handle))
            .collect()
    }

    pub(crate) fn quit_all(cx: &mut App) {
        // Check the whole desktop before removing a single window. Prefer a window
        // with pending work so "Show transfers" leads straight to that work.
        let windows = Self::open_workspaces(cx);
        let Some(owner) = windows.iter().min_by_key(|owner| {
            let w = owner.read(cx);
            (
                w.transfers.exit == Exit::Idle && w.exit_blocker(cx).is_none(),
                !w.transfers.busy(),
                !w.needs_confirmation(Scope::Quit, cx),
                Some(w.handle) != cx.active_window(),
            )
        }) else {
            return;
        };
        let w = owner.read(cx);
        if w.transfers.exit != Exit::Idle
            || w.exit_blocker(cx).is_some()
            || w.needs_confirmation(Scope::Quit, cx)
        {
            let _ = w.handle.update(cx, |_, win, cx| {
                owner.update(cx, |w, cx| w.confirm_exit(Scope::Quit, win, cx));
            });
        } else {
            Self::close_windows(windows, cx);
        }
    }

    fn close_windows(windows: Vec<Entity<Self>>, cx: &mut App) {
        for owner in windows {
            let handle = owner.read(cx).handle;
            let _ = handle.update(cx, |_, win, cx| {
                owner.update(cx, |w, cx| w.stop_and_exit(win, cx));
            });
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

    fn needs_confirmation(&self, scope: Scope, cx: &App) -> bool {
        self.transfers.busy()
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| !editor.read(cx).dirty_names(cx).is_empty())
            || (scope.prompt_enabled(&self.settings)
                && self.files.values().any(|slot| {
                    slot.session.is_some()
                        || slot.shell.as_ref().is_some_and(|s| s.read(cx).running())
                }))
    }

    pub(crate) fn request_exit(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let open = cx.windows();
        let mut scope = Scope::LastWindow;
        for other in Self::other_workspaces(cx) {
            let w = other.read(cx);
            if !open.contains(&w.handle) || w.transfers.exit.stopping() {
                continue;
            }
            if w.transfers.exit == Exit::Confirm(Scope::Quit) {
                let handle = w.handle;
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, win, _| win.activate_window());
                });
                return false;
            }
            scope = Scope::Window;
        }
        if self.transfers.exit == Exit::Idle
            && self.exit_blocker(cx).is_none()
            && !self.needs_confirmation(scope, cx)
        {
            self.finish_window(win, cx);
            return true;
        }
        self.confirm_exit(scope, win, cx);
        false
    }

    fn confirm_exit(&mut self, scope: Scope, win: &mut Window, cx: &mut Context<Self>) {
        // A native close button can be clicked while another application is
        // active. Kit captures the previous control and focuses the new dialog.
        cx.activate(true);
        win.activate_window();
        if let Some(reason) = self.exit_blocker(cx) {
            self.notice = Some(label(reason));
            cx.notify();
            return;
        }
        if self.transfers.exit != Exit::Idle {
            return;
        }
        self.transfers.exit = Exit::Confirm(scope);
        let owner = cx.weak_entity();
        let dont_ask = cx.new(|_| false);
        let quit = scope != Scope::Window;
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
                .title(label(if quit {
                    "transfer.exit.quit"
                } else {
                    "transfer.exit.title"
                }));
            if w.transfers.exit.stopping() {
                return dialog
                    .keyboard(false)
                    .close_button(false)
                    .child(label("transfer.exit.wait"));
            }
            let windows = scope.targets(&workspace, cx);
            let summary = ExitSummary::collect(&windows, cx);
            let busy = !summary.jobs.is_empty();
            let show_choice = scope.prompt_enabled(&w.settings) && !summary.sessions.is_empty();
            let jobs = windows
                .iter()
                .flat_map(|owner| &owner.read(cx).transfers.jobs)
                .filter(|j| j.pending())
                .map(|j| {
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
            let dont_ask = dont_ask.clone();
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
                        .when(!summary.drafts.is_empty(), |d| {
                            d.child(label("editor.dirty"))
                                .child(summary.drafts.join("\n"))
                        })
                        .when(!summary.sessions.is_empty(), |d| {
                            d.child(label(if quit {
                                "transfer.exit.quit_sessions"
                            } else {
                                "transfer.exit.sessions"
                            }))
                            .child(summary.sessions.join("\n"))
                        })
                        .when(busy, |d| {
                            d.child(label(if quit {
                                "transfer.exit.quit_jobs"
                            } else {
                                "transfer.exit.jobs"
                            }))
                            .children(jobs)
                        }),
                )
                .when(show_choice, |dialog| {
                    dialog.child(commands::dont_ask_again(&dont_ask, cx))
                })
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
                                .label(label(match (quit, busy) {
                                    (true, true) => "transfer.exit.quit_stop",
                                    (true, false) => "menu.quit",
                                    (false, true) => "transfer.exit.stop",
                                    (false, false) => "transfer.exit.confirm",
                                }))
                                .on_click(move |_, win, cx| {
                                    let disable_prompt = show_choice && *dont_ask.read(cx);
                                    if let Some(owner) = confirm.upgrade() {
                                        Self::accept_exit(
                                            &owner,
                                            &summary,
                                            disable_prompt,
                                            win,
                                            cx,
                                        );
                                    }
                                }),
                        ),
                )
        });
    }

    fn accept_exit(
        owner: &Entity<Self>,
        summary: &ExitSummary,
        disable_prompt: bool,
        win: &mut Window,
        cx: &mut App,
    ) {
        let Exit::Confirm(scope) = owner.read(cx).transfers.exit else {
            return;
        };
        let targets = scope.targets(owner, cx);
        // Other windows remain interactive. Never discard work that was not
        // included in the decision, or bypass a lock acquired in the meantime.
        if ExitSummary::collect(&targets, cx) != *summary {
            win.refresh();
            return;
        }
        if targets.iter().any(|target| {
            let w = target.read(cx);
            w.exit_blocker(cx).is_some() || (target != owner && w.transfers.exit != Exit::Idle)
        }) {
            win.close_dialog(cx);
            owner.update(cx, |w, _| w.transfers.exit = Exit::Idle);
            if scope == Scope::Quit {
                cx.defer(Self::quit_all);
            }
            return;
        }
        if disable_prompt {
            owner.update(cx, |w, cx| {
                match scope {
                    Scope::Window => w.settings.confirm_close_window = false,
                    Scope::LastWindow | Scope::Quit => w.settings.confirm_quit = false,
                }
                w.save_settings(cx);
            });
        }
        cx.defer(move |cx| Self::close_windows(targets, cx));
    }

    fn review_before_exit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.transfers.exit = Exit::Idle;
        if let Some(dialog) = self.transfers.decision.take() {
            win.close_dialog_by_id(dialog, cx);
        }
        self.transfers.show_operations_panel = true;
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

    fn stop_and_exit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.transfers.busy() && self.transfers.exit == Exit::Idle {
            win.open_dialog(cx, |dialog, _, _| {
                dialog
                    .centered()
                    .keyboard(false)
                    .close_button(false)
                    .overlay_closable(false)
                    .title(label("transfer.exit.quit"))
                    .child(label("transfer.exit.wait"))
            });
        }
        self.transfers.exit = Exit::Stopping;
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
