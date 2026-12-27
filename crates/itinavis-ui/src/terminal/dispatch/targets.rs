use super::*;

/// A tab ID alone is insufficient. A reconnect or a tab transferred to a
/// different window must not inherit a previous session's selection.
#[derive(Clone)]
pub(super) struct Recipient {
    pub(super) id: PaneId,
    pub(super) group: PaneId,
    pub(super) visible: bool,
    pub(super) name: String,
    pub(super) shell: WeakEntity<Shell>,
    pub(super) epoch: u64,
    pub(super) checked: bool,
}

impl Recipient {
    fn key(&self) -> (PaneId, PaneId, bool, EntityId, u64) {
        (
            self.id,
            self.group,
            self.visible,
            self.shell.entity_id(),
            self.epoch,
        )
    }

    pub(super) fn live(&self, workspace: &Workspace, cx: &App) -> Option<Entity<Shell>> {
        let session = workspace.command_session(self.id, cx)?;
        (session.entity_id() == self.shell.entity_id() && session.read(cx).epoch == self.epoch)
            .then(|| session.clone())
    }
}

impl Workspace {
    pub(super) fn command_session(&self, id: PaneId, cx: &App) -> Option<&Entity<Shell>> {
        let slot = self.files.get(&id)?;
        if !slot.terminal_tab || slot.attempt.is_some() || slot.resume.is_some() {
            return None;
        }
        slot.shell
            .as_ref()
            .filter(|s| s.read(cx).running() && !s.read(cx).locked())
    }

    pub(crate) fn preview_terminal_draft(&self, id: PaneId, cx: &App) -> Option<SharedString> {
        let shell = self.command_session(id, cx)?.read(cx);
        Some(
            shell
                .draft
                .as_ref()
                .map(|input| input.read(cx).value())
                .unwrap_or_default(),
        )
    }

    pub(crate) fn has_command_targets(&self, cx: &App) -> bool {
        self.files
            .keys()
            .any(|&id| self.command_session(id, cx).is_some())
    }

    pub(crate) fn dispatch_blocked(&self, cx: &App) -> bool {
        self.files.get(&self.active).is_none_or(|slot| {
            slot.attempt.is_some() || slot.resume.is_some() || self.locked(self.active, cx)
        })
    }

    pub(crate) fn sending_commands(&self, cx: &App) -> bool {
        self.command_dispatch
            .as_ref()
            .is_some_and(|form| form.read(cx).sending())
    }

    /// A workspace or tab change can unmount the entire bar. Explicit
    /// commands cannot keep running invisibly on the previous tab.
    pub(crate) fn cancel_dispatch(&mut self, cx: &App) {
        if self.sending_commands(cx) {
            self.notice = Some(itinavis::label_in(
                "command.dispatch.series_cancel",
                self.settings.language,
            ));
        }
        self.command_dispatch = None;
    }

    pub(super) fn current_recipient(&self, cx: &App) -> Option<PaneId> {
        if self.command_session(self.active, cx).is_some() {
            Some(self.active)
        } else {
            self.linked_shell(self.active, cx)
        }
    }

    pub(super) fn recipients(&self, current: Option<PaneId>, cx: &App) -> Vec<Recipient> {
        self.ordered_recipients(&self.tab_pane_order(), current, cx)
    }

    fn ordered_recipients(
        &self,
        pane_order: &[PaneId],
        current: Option<PaneId>,
        cx: &App,
    ) -> Vec<Recipient> {
        let mut targets = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let active = self.current_recipient(cx);
        let current_shell = current.and_then(|id| self.command_session(id, cx));
        for &group in pane_order {
            let Some(tabs) = self.groups.get(&group) else {
                continue;
            };
            for &id in &tabs.tabs {
                let Some(shell) = self.command_session(id, cx) else {
                    continue;
                };
                if (current_shell == Some(shell) && current != Some(id))
                    || !seen.insert(shell.entity_id())
                {
                    continue;
                }
                let visible = if self.expanded || self.solo {
                    id == self.active
                } else {
                    tabs.active == id && !self.preview.as_ref().is_some_and(|p| p.covers(group))
                };
                targets.push(Recipient {
                    id,
                    group,
                    visible,
                    name: self.display_name(id, cx),
                    shell: shell.downgrade(),
                    epoch: shell.read(cx).epoch,
                    checked: Some(id) == active,
                });
            }
        }
        targets
    }

    pub(crate) fn refresh_recipient_names(&self, cx: &mut App) {
        if let Some(form) = &self.command_dispatch {
            form.update(cx, |bar, cx| {
                // Renaming one shell can also renumber its siblings. Keep
                // the original sessions and delivery order, even mid-send.
                for target in &mut bar.targets {
                    if target.live(self, cx).is_some() {
                        target.name = self.display_name(target.id, cx);
                    }
                }
                cx.notify();
            });
        }
    }

    fn command_draft(
        &self,
        current: Option<PaneId>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        let shell = current.and_then(|id| self.command_session(id, cx));
        shell
            .and_then(|s| s.read(cx).draft.clone())
            .unwrap_or_else(|| {
                let input = cx.new(|cx| Dispatch::new_input(win, cx));
                if let Some(s) = shell {
                    s.update(cx, |s, _| s.draft = Some(input.clone()));
                }
                input
            })
    }

    pub(super) fn create_dispatch(
        &self,
        manual: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Dispatch>> {
        let current = self.current_recipient(cx);
        let pane_order = self.tab_pane_order();
        let targets = self.ordered_recipients(&pane_order, current, cx);
        if targets.is_empty() || (!manual && !targets.iter().any(|r| r.checked)) {
            return None;
        }
        let input = self.command_draft(current, win, cx);
        let owner = cx.weak_entity();
        let bar = cx.new(|cx: &mut Context<Dispatch>| {
            let keys = cx.focus_handle();
            cx.on_focus(&keys, win, |_, _, cx| cx.notify()).detach();
            cx.on_blur(&keys, win, |_, _, cx| cx.notify()).detach();
            Dispatch {
                owner,
                active: self.active,
                pane_order,
                current,
                mode: RecipientMode::Active,
                targets,
                input,
                manual,
                picker: manual,
                picker_focus: cx.focus_handle(),
                collapsed_panes: Default::default(),
                picker_x: None,
                error: None,
                switch_enter: false,
                direct: false,
                keys,
                pending: VecDeque::new(),
            }
        });
        // The tab strip belongs to the workspace. Its markers follow this
        // exact bar, including focus changes within direct input.
        cx.observe(&bar, |_, _, cx| cx.notify()).detach();
        Some(bar)
    }

    pub(crate) fn stage_terminal_draft(
        &mut self,
        text: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.sending_commands(cx) || self.command_session(self.active, cx).is_none() {
            return false;
        }
        let Some(form) = self.create_dispatch(false, win, cx) else {
            return false;
        };
        let input = form.read(cx).input.clone();
        let previous = input.read(cx).value();
        if !previous.is_empty() && previous.as_str() != text {
            return false;
        }
        input.update(cx, |field, cx| {
            field.set_value(text.to_owned(), win, cx);
            field.focus(win, cx);
        });
        self.command_dispatch = Some(form);
        cx.notify();
        true
    }

    /// The menu, mouse and shortcut open the same recipient popup.
    pub(crate) fn send_dialog(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.show_recipients(None, win, cx);
    }

    pub(crate) fn show_recipients(
        &mut self,
        x: Option<Pixels>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sending_commands(cx) || self.dispatch_blocked(cx) {
            return;
        }
        if let Some(form) = &self.command_dispatch
            && form.read(cx).active == self.active
        {
            let form = form.clone();
            let current = form.read(cx).current;
            let targets = self.recipients(current, cx);
            form.update(cx, |s, cx| {
                s.refresh(targets);
                s.manual |= self.command_session(self.active, cx).is_none();
                s.picker = true;
                s.picker_x = x;
                s.focus(win, cx);
                cx.notify();
            });
            return;
        }
        self.command_dispatch = self.create_dispatch(true, win, cx);
        if let Some(form) = &self.command_dispatch {
            form.update(cx, |s, cx| {
                s.picker_x = x;
                s.focus(win, cx);
            });
        } else {
            self.notice = Some(label("terminal.missing"));
        }
        cx.notify();
    }

    // Keep the terminal draft and selection alive between tabs. Only the
    // visible command bar can receive saved commands or insertions.
    pub(super) fn visible_dispatch(&self, cx: &App) -> Option<&Entity<Dispatch>> {
        let form = self.command_dispatch.as_ref()?;
        let bar = form.read(cx);
        (bar.active == self.active
            && !self.dispatch_blocked(cx)
            && (self.files[&self.active].terminal_tab || bar.manual)
            && !bar.targets.is_empty())
        .then_some(form)
    }

    pub(crate) fn hide_recipient_bar(&self, cx: &mut App) {
        if let Some(form) = &self.command_dispatch
            && form.read(cx).manual
        {
            form.update(cx, |bar, cx| {
                bar.manual = false;
                bar.picker = false;
                cx.notify();
            });
        }
    }

    pub(crate) fn terminal_command_bar(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let slot = self.files.get(&self.active)?;
        let blocked = self.dispatch_blocked(cx);
        // A linked terminal is a possible recipient, never a reason to replace
        // the folder's command field or its draft when the user changes sides.
        let terminal = slot.terminal_tab;
        if let Some(form) = &self.command_dispatch {
            let bar = form.read(cx);
            let draft_owner = bar.targets.iter().find(|r| Some(r.id) == bar.current);
            let stale_draft =
                bar.current.is_some() && draft_owner.is_none_or(|r| r.live(self, cx).is_none());
            // A transfer rebinds the shell (and its draft) in another window.
            // Only a closed tab may leave its draft with this window's bar.
            let draft_closed = draft_owner.is_some_and(|r| {
                !self.files.contains_key(&r.id)
                    && r.shell
                        .upgrade()
                        .is_none_or(|s| s.read(cx).epoch == r.epoch)
            });
            let pane_order = self.tab_pane_order();
            let switched = bar.active != self.active;
            let follow = bar.mode == RecipientMode::Active
                && (switched || stale_draft || bar.current.is_none())
                && terminal
                && !blocked;
            let current = if follow {
                self.current_recipient(cx)
            } else {
                bar.current.filter(|_| !draft_closed && !stale_draft)
            };
            let targets = self.ordered_recipients(&pane_order, current, cx);
            // A pane can change its displayed tab without a focus or layout change.
            // Compare live identities too, so reconnects never inherit manual checks.
            let changed = (follow && current != bar.current)
                || switched
                || bar.pane_order != pane_order
                || stale_draft
                || !bar
                    .targets
                    .iter()
                    .map(Recipient::key)
                    .eq(targets.iter().map(Recipient::key));
            if bar.sending() {
                if switched || blocked || stale_draft {
                    self.cancel_dispatch(cx);
                }
            } else if changed {
                let input = (follow || (stale_draft && !draft_closed))
                    .then(|| self.command_draft(current, win, cx));
                form.update(cx, |s, cx| {
                    s.sync_targets(targets);
                    if let Some(input) = input {
                        s.input = input;
                    }
                    s.pane_order = pane_order;
                    s.active = self.active;
                    s.current = current;
                    if switched || blocked {
                        s.picker = false;
                        s.manual = false;
                    }
                    cx.notify();
                });
            }
        }
        if !blocked && self.command_dispatch.is_none() && terminal {
            self.command_dispatch = self.create_dispatch(false, win, cx);
        }
        self.visible_dispatch(cx)
            .cloned()
            .map(|form| form.into_any_element())
    }
}

impl Dispatch {
    pub(super) fn sync_targets(&mut self, mut targets: Vec<Recipient>) {
        self.collapsed_panes
            .retain(|group| targets.iter().any(|r| r.group == *group));
        for target in &mut targets {
            target.checked = match self.mode {
                RecipientMode::Active => target.checked,
                RecipientMode::Visible => target.visible,
                RecipientMode::Manual => self.selected().any(|old| {
                    old.id == target.id
                        && old.shell.entity_id() == target.shell.entity_id()
                        && old.epoch == target.epoch
                }),
            };
        }
        self.targets = targets;
    }

    fn refresh(&mut self, targets: Vec<Recipient>) {
        if self.sending() {
            return;
        }
        self.sync_targets(targets);
        self.error = None;
    }

    pub(super) fn toggle_picker(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.toggle_picker_at(None, win, cx);
    }

    pub(super) fn toggle_picker_at(
        &mut self,
        x: Option<Pixels>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sending() {
            return;
        }
        if !self.picker
            && let Some(owner) = self.owner.upgrade()
        {
            self.refresh(owner.read(cx).recipients(self.current, cx));
        }
        self.picker = !self.picker;
        self.picker_x = x;
        self.focus(win, cx);
        cx.notify();
    }

    pub(super) fn dismiss(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.sending() {
            return;
        }
        let _ = self.owner.update(cx, |w, cx| {
            w.command_dispatch = None;
            if let Some(shell) = w.shell() {
                win.focus(&shell.read(cx).focus.clone(), cx);
            } else {
                win.focus(&w.focus, cx);
            }
            cx.notify();
        });
    }
}
