use super::*;

/// One submission owns the login while it resolves. Editing or cancelling
/// drops the attempt and invalidates queued requests and late stream results.
pub(crate) struct PendingQuickConnect {
    pub(super) dialog: Option<WeakEntity<QuickConnectDialog>>,
    address: String,
    anchor: PaneId,
    pane: Option<EntityId>,
    next_id: PaneId,
    attempt: Option<Entity<Attempt>>,
}

impl PendingQuickConnect {
    fn current(&self, w: &Workspace) -> bool {
        match self.pane {
            Some(pane) => w
                .files
                .get(&self.anchor)
                .is_some_and(|s| s.pane.entity_id() == pane),
            None => w.files.is_empty() && w.next_id == self.next_id,
        }
    }
}

impl Workspace {
    pub(super) fn cancel_quick_connect(
        &mut self,
        dialog: Option<WeakEntity<QuickConnectDialog>>,
        edited: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pending) = &self.pending_quick_connect else {
            return false;
        };
        let pending = pending.read(cx);
        // A change from the same frame can arrive after Enter or the button.
        if pending.dialog != dialog || edited == Some(pending.address.as_str()) {
            return false;
        }
        self.pending_quick_connect = None;
        cx.notify();
        true
    }

    pub(super) fn begin_quick_connect(
        &mut self,
        anchor: PaneId,
        address: &str,
        dialog: Option<WeakEntity<QuickConnectDialog>>,
        cx: &mut Context<Self>,
    ) -> EntityId {
        let pending = cx.new(|_| PendingQuickConnect {
            dialog,
            address: address.to_owned(),
            anchor,
            pane: self.files.get(&anchor).map(|s| s.pane.entity_id()),
            next_id: self.next_id,
            attempt: None,
        });
        let id = pending.entity_id();
        self.pending_quick_connect = Some(pending);
        id
    }

    pub(in crate::remote) fn resolve_quick_connect(
        &mut self,
        id: EntityId,
        req: Request,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = self
            .pending_quick_connect
            .as_ref()
            .filter(|p| p.entity_id() == id)
        else {
            return;
        };
        let owner = cx.weak_entity();
        let attempt = cx.new(|cx| Attempt::new(owner, req.anchor, req, false, win, cx));
        pending.update(cx, |p, _| p.attempt = Some(attempt));
    }

    /// Return true only if this submission still owns its field and may open a tab.
    pub(crate) fn finish_quick_connect(
        &mut self,
        id: EntityId,
        error: Option<&'static str>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pending) = self.pending_quick_connect.take_if(|p| p.entity_id() == id) else {
            return false;
        };
        cx.notify();
        let dialog_open = win.has_active_dialog(cx);
        let pending = pending.read(cx);
        if dialog_open != pending.dialog.is_some() {
            return false;
        }
        if let Some(dialog) = &pending.dialog {
            let Some(form) = dialog.upgrade() else {
                return false;
            };
            if !pending.current(self)
                || form.read(cx).input.read(cx).value().as_str() != pending.address
            {
                form.update(cx, |form, cx| {
                    form.connecting = false;
                    cx.notify();
                });
                return false;
            }
            if let Some(key) = error {
                form.update(cx, |form, cx| {
                    form.connecting = false;
                    form.error = Some(key);
                    form.input.update(cx, |input, cx| input.focus(win, cx));
                    cx.notify();
                });
            } else if let Some(id) = form.read(cx).dialog {
                win.close_dialog_by_id(id, cx);
            }
        } else if !pending.current(self)
            || self.enter_host.read(cx).value().as_str() != pending.address
        {
            return false;
        } else if let Some(key) = error {
            self.enter_host_error = Some(key);
            self.enter_host.update(cx, |input, cx| input.focus(win, cx));
        } else {
            self.enter_host
                .update(cx, |input, cx| input.set_value("", win, cx));
        }
        if error.is_some() {
            transfer::signal(self.settings.transfer.sound_disconnect);
        }
        error.is_none()
    }
}
