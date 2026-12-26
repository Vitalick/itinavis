//! Ephemeral input and output lock for interactive terminals. No lock state,
//! password or digest is serialized with the connection or the workspace.
use super::*;
use gpui_kit::component::dialog::DialogId;
use ring::{
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use std::num::NonZeroU32;

const ITERATIONS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();

pub(super) struct Guard {
    salt: [u8; 16],
    digest: [u8; 32],
}

impl Guard {
    fn new(password: &str) -> Option<Self> {
        let mut salt = [0; 16];
        SystemRandom::new().fill(&mut salt).ok()?;
        let mut digest = [0; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            ITERATIONS,
            &salt,
            password.as_bytes(),
            &mut digest,
        );
        Some(Self { salt, digest })
    }
    fn matches(&self, password: &str) -> bool {
        pbkdf2::verify(
            pbkdf2::PBKDF2_HMAC_SHA256,
            ITERATIONS,
            &self.salt,
            password.as_bytes(),
            &self.digest,
        )
        .is_ok()
    }
}

struct Target {
    shell: WeakEntity<Shell>,
    epoch: u64,
    guard: Option<Arc<Guard>>,
}

struct TerminalLockForm {
    password: Entity<InputState>,
    repeat: Entity<InputState>,
    targets: Vec<Target>,
    owner: WeakEntity<Workspace>,
    dialog: Option<DialogId>,
    busy: bool,
    failed: bool,
}

impl TerminalLockForm {
    fn submit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let password = self.password.read(cx).value();
        let lock = self.targets[0].guard.is_none();
        if password.is_empty() || (lock && password != self.repeat.read(cx).value()) {
            self.failed = true;
            cx.notify();
            return;
        }
        let mut guards = Vec::new();
        for guard in self.targets.iter().filter_map(|t| t.guard.as_ref()) {
            if !guards.iter().any(|g| Arc::ptr_eq(g, guard)) {
                guards.push(guard.clone());
            }
        }
        self.busy = true;
        self.failed = false;
        for input in [&self.password, &self.repeat] {
            input.update(cx, |field, cx| field.set_value("", win, cx));
        }
        cx.notify();
        let job = cx.background_spawn(async move {
            if lock {
                Guard::new(&password).map(|g| Some(Arc::new(g)))
            } else {
                guards
                    .iter()
                    .all(|guard| guard.matches(&password))
                    .then_some(None)
            }
        });
        cx.spawn_in(win, async move |owner, cx| {
            let result = job.await;
            let _ = owner.update_in(cx, |form, win, cx| {
                form.busy = false;
                if let Some(guard) = result
                    && form.apply(guard, cx)
                {
                    if let Some(id) = form.dialog {
                        win.close_dialog_by_id(id, cx);
                    }
                } else {
                    form.failed = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn apply(&self, guard: Option<Arc<Guard>>, cx: &mut Context<Self>) -> bool {
        let Some(w) = self.owner.upgrade() else {
            return false;
        };
        let mut sessions = Vec::new();
        for target in &self.targets {
            let Some(shell) = target.shell.upgrade() else {
                return false;
            };
            if shell.read(cx).epoch != target.epoch
                || shell.read(cx).owner.entity_id() != w.entity_id()
            {
                return false;
            }
            sessions.push(shell);
        }
        for session in sessions {
            session.update(cx, |s, cx| {
                s.epoch += 1;
                s.guard = guard.clone();
                s.display.invalidate();
                s.recording = None;
                s.end_inspection(cx);
                s.draft = None;
                s.auto_files = false;
                s.pointer.selected = None;
                s.search = Default::default();
                cx.notify();
            });
        }
        w.update(cx, |_, cx| cx.notify());
        true
    }
}

impl Render for TerminalLockForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let locking = self.targets[0].guard.is_none();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(format!(
                "{} · {}",
                label("command.dispatch.recipients"),
                self.targets.len()
            ))
            .when(locking, |d| d.child(label("terminal.lock.hint")))
            .child(label("terminal.lock.passphrase"))
            .child(
                Input::new(&self.password)
                    .id("guard-password")
                    .disabled(self.busy)
                    .aria_label(label("terminal.lock.passphrase")),
            )
            .when(locking, |d| {
                d.child(label("terminal.lock.repeat")).child(
                    Input::new(&self.repeat)
                        .id("guard-repeat")
                        .disabled(self.busy)
                        .aria_label(label("terminal.lock.repeat")),
                )
            })
            .when(self.busy, |d| d.child(label("status.working")))
            .when(self.failed, |d| {
                d.child(
                    div()
                        .text_color(cx.theme().danger)
                        .child(label("terminal.lock.failed")),
                )
            })
    }
}

impl Shell {
    pub(crate) fn locked(&self) -> bool {
        self.guard.is_some()
    }
    pub(crate) fn running(&self) -> bool {
        !self.closed
    }
}

impl Workspace {
    pub(crate) fn locked(&self, id: PaneId, cx: &App) -> bool {
        self.files
            .get(&id)
            .and_then(|s| s.shell.as_ref())
            .is_some_and(|s| s.read(cx).locked())
    }

    pub(crate) fn lock_dialog(
        &mut self,
        id: PaneId,
        all: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let unlock = if all {
            self.files.keys().any(|&id| self.locked(id, cx))
        } else {
            self.locked(id, cx)
        };
        let mut seen = std::collections::BTreeSet::new();
        let mut targets = Vec::new();
        for (&tab, slot) in &self.files {
            if !all && id != tab {
                continue;
            }
            if let Some(shell) = &slot.shell
                && seen.insert(shell.entity_id())
                && shell.read(cx).locked() == unlock
            {
                targets.push(Target {
                    shell: shell.downgrade(),
                    epoch: shell.read(cx).epoch,
                    guard: shell.read(cx).guard.clone(),
                });
            }
        }
        if targets.is_empty() {
            self.notice = Some(label("terminal.missing"));
            cx.notify();
            return;
        }
        let owner = cx.weak_entity();
        let form = cx.new(|cx| TerminalLockForm {
            owner,
            targets,
            dialog: None,
            password: cx.new(|cx| InputState::new(win, cx).masked(true)),
            repeat: cx.new(|cx| InputState::new(win, cx).masked(true)),
            busy: false,
            failed: false,
        });
        let field = form.read(cx).password.clone();
        let view = form.clone();
        let action = if unlock {
            "terminal.lock.unlock"
        } else {
            "terminal.lock.action"
        };
        let id = win.open_alert_dialog(cx, move |d, _, _| {
            let form = view.clone();
            d.confirm()
                .title(label(action))
                .footer(commands::buttons(action))
                .child(form.clone())
                .on_ok(move |_, win, cx| {
                    form.update(cx, |s, cx| s.submit(win, cx));
                    false
                })
        });
        form.update(cx, |s, _| s.dialog = Some(id));
        win.on_next_frame(move |win, cx| field.update(cx, |f, cx| f.focus(win, cx)));
    }
}
