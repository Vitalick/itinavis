//! A login owns its worker, prompts and result. Replacing a tab, retrying or
//! cancelling drops its receiver, which interrupts the SSH transport.
use super::*;
use crate::controls::Checkbox;
use itinavis_ssh::{Agent, Answer, Guide, LoginEvent, Prompt, RotationBlock};
use profiles::vault::{Lifetime, LoginKey};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

mod render;
pub(super) use render::stage_name;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) use tests::{PendingHandshake, PendingLookup};

struct Question {
    prompt: Prompt,
    reply: async_channel::Sender<Answer>,
    inputs: Vec<Entity<InputState>>,
    checking: bool,
    verified: bool,
}

struct Remember {
    scope: Lifetime,
    secret: Zeroizing<String>,
}

impl Remember {
    // Called only for the method that actually completed authentication.
    fn persist(
        self,
        request: &Request,
        method: &AuthMethod,
        identity: Option<LoginKey>,
        migrating: Option<LoginKey>,
    ) -> Result<LoginKey, &'static str> {
        let binding = match method {
            AuthMethod::Key(_) => identity,
            AuthMethod::Password => request
                .profile
                .map(|id| LoginKey::new(id, &request.options, None, None)),
            _ => None,
        }
        .ok_or("ssh.error.store")?;
        binding
            .clone()
            .store(self.scope, self.secret)
            .map_err(|_| "ssh.error.store")?;
        if let Some(old) = migrating {
            old.forget().map_err(|_| "vault.error")?;
        }
        Ok(binding)
    }
}

#[derive(Default)]
struct Choices {
    password: bool,
    key: bool,
    interactive: bool,
    known: bool,
}

enum SavedKeys {
    Closed,
    Loading { _task: Task<()> },
    Open(Result<Vec<(PathBuf, String)>, &'static str>),
}

struct BlockedKey {
    fingerprint: String,
    reason: &'static str,
    guidance: &'static str,
}

pub(crate) struct Attempt {
    owner: WeakEntity<Workspace>,
    id: PaneId,
    replacing: bool,
    request: Request,
    stage: Stage,
    started: Instant,
    progress: Vec<Stage>,
    problem: Option<&'static str>,
    blocked_key: Option<BlockedKey>,
    pending: Option<Question>,
    choices: Choices,
    user: Entity<InputState>,
    saved_keys: SavedKeys,
    retry_error: Option<&'static str>,
    scope: Lifetime,
    save: bool,
    secret: Option<Remember>,
    previous: Option<LoginKey>,
    identity: Option<LoginKey>,
    migrating: Option<LoginKey>,
    accepted: Option<(AuthMethod, Option<String>)>,
    worker: Option<Task<()>>,
    tick: Option<Task<()>>,
}

impl Attempt {
    pub(super) fn new(
        owner: WeakEntity<Workspace>,
        id: PaneId,
        request: Request,
        replacing: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut attempt = Self::idle(owner, id, request, replacing, win, cx);
        attempt.run(true, win, cx);
        if let (Some(id), Some(key)) = (attempt.request.quick_connect, attempt.problem) {
            let owner = attempt.owner.clone();
            win.defer(cx, move |win, cx| {
                let _ = owner.update(cx, |w, cx| w.finish_quick_connect(id, Some(key), win, cx));
            });
        }
        attempt
    }

    fn idle(
        owner: WeakEntity<Workspace>,
        id: PaneId,
        request: Request,
        replacing: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let user =
            cx.new(|cx| InputState::new(win, cx).default_value(request.options.user.clone()));
        cx.subscribe_in(&user, win, |a, _, event: &InputEvent, win, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && a.problem.is_some()
                && a.can_change_method()
            {
                a.retry(a.request.method.clone(), win, cx);
            }
        })
        .detach();
        Self {
            owner,
            id,
            replacing,
            request,
            stage: Stage::Resolve,
            started: Instant::now(),
            progress: Vec::new(),
            problem: None,
            blocked_key: None,
            pending: None,
            choices: Choices::default(),
            user,
            saved_keys: SavedKeys::Closed,
            retry_error: None,
            scope: Lifetime::Once,
            save: false,
            secret: None,
            previous: None,
            identity: None,
            migrating: None,
            accepted: None,
            worker: None,
            tick: None,
        }
    }

    pub(super) fn profile(&self) -> Option<u64> {
        self.request.profile
    }

    pub(super) fn can_retry(&self) -> bool {
        self.problem.is_some() && self.request.storage.is_none() && self.blocked_key.is_none()
    }

    pub(super) fn retry_failed(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.can_retry() {
            self.retry(self.request.method.clone(), win, cx);
        }
    }

    fn run(&mut self, initial: bool, win: &mut Window, cx: &mut Context<Self>) {
        if let Err(key) = self.request.prepare_plugins() {
            self.problem = Some(key);
            cx.notify();
            return;
        }
        self.worker.take();
        self.tick.take();
        self.pending = None;
        self.accepted = None;
        self.scope = Lifetime::Once;
        self.identity = None;
        self.migrating = None;
        self.secret = None;
        self.phase_reset();
        let mut req = self.request.clone();
        let secret = Zeroizing::new(std::mem::take(&mut self.request.options.password));
        self.request.credentials = None;
        if !secret.is_empty() {
            self.secret = Some(Remember {
                scope: Lifetime::Once,
                secret,
            });
        }
        let (events, rx) = async_channel::bounded(16);
        let (done, result) = async_channel::bounded(1);
        // Decoding a key and waiting for interactive answers must not occupy
        // a GPUI worker or block unrelated file IO.
        let transport = Some(events);
        #[cfg(test)]
        let transport = transport.filter(|sender| !tests::pending_login(cx, sender, &done));
        if let Some(events) = transport
            && std::thread::Builder::new()
                .name("itinavis-login".into())
                .spawn(move || {
                    let opened = Opened::connect(&mut req, events);
                    let _ = done.send_blocking(opened);
                })
                .is_err()
        {
            self.problem = Some("ssh.connection_error");
            self.secret = None;
            self.signal_failure(cx);
            cx.notify();
            return;
        }
        self.tick = Some(cx.spawn(async move |attempt, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if attempt.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));
        self.worker = Some(cx.spawn_in(win, async move |owner, cx| {
            while let Ok(event) = rx.recv().await {
                if owner
                    .update_in(cx, |attempt, win, cx| {
                        attempt.event(event, initial, win, cx)
                    })
                    .is_err()
                {
                    return;
                }
            }
            let response = result.recv().await.unwrap_or(Err(ConnectError::Cancelled));
            let _ = owner.update_in(cx, |attempt, win, cx| {
                attempt.tick = None;
                attempt.pending = None;
                match response {
                    Ok(opened) => {
                        if attempt.attach_quick_connect(win, cx) {
                            attempt.finish(opened, win, cx);
                        }
                    }
                    Err(error) => {
                        attempt.set_problem(&error);
                        if let Some(id) = attempt.request.quick_connect.take() {
                            let _ = attempt.owner.update(cx, |w, cx| {
                                w.finish_quick_connect(id, attempt.problem, win, cx)
                            });
                            return;
                        }
                        if !matches!(error, ConnectError::Cancelled) {
                            attempt.signal_failure(cx);
                        }
                        attempt.secret = None;
                        attempt.notify(cx);
                    }
                }
            });
        }));
        cx.notify();
    }

    // The provider emits Network after its own lookup. Move this same login
    // into the requested tab, preserving its prompts, host name and transport.
    fn attach_quick_connect(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.request.quick_connect.take() else {
            return true;
        };
        let attempt = cx.entity();
        self.owner
            .update(cx, |w, cx| {
                if !w.finish_quick_connect(id, None, win, cx) {
                    return false;
                }
                (self.id, self.replacing) = w.connection_tab(&self.request, win, cx);
                w.attach_attempt(self.id, attempt, win, cx);
                true
            })
            .unwrap_or(false)
    }

    fn signal_failure(&self, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        let entity = cx.entity_id();
        let id = self.id;
        cx.defer(move |cx| {
            if let Some(owner) = owner.upgrade() {
                let w = owner.read(cx);
                if w.files
                    .get(&id)
                    .and_then(|s| s.attempt.as_ref())
                    .is_some_and(|a| a.entity_id() == entity)
                {
                    if let Some(shell) = w.files[&id].shell.clone() {
                        shell.update(cx, |s, cx| {
                            s.record_ssh_retry(terminal::ssh_log::Retry::Failed, cx)
                        });
                    }
                    transfer::signal(owner.read(cx).settings.transfer.sound_disconnect);
                }
            }
        });
    }

    fn phase_reset(&mut self) {
        self.started = Instant::now();
        self.stage = Stage::Resolve;
        self.progress = vec![Stage::Resolve];
        self.problem = None;
        self.blocked_key = None;
        self.saved_keys = SavedKeys::Closed;
        self.retry_error = None;
        self.choices = Choices::default();
    }

    fn set_problem(&mut self, error: &ConnectError) {
        self.problem = Some(problem(error, self.stage));
        self.blocked_key = match error {
            ConnectError::BlockedRotation {
                fingerprint,
                reason,
            } => Some(BlockedKey {
                fingerprint: fingerprint.clone(),
                reason: match reason {
                    RotationBlock::Hashed => "ssh.host_key.hashed",
                    RotationBlock::Aliases => "ssh.host_key.aliases",
                    RotationBlock::Ambiguous => "ssh.host_key.ambiguous",
                    RotationBlock::NonRegular => "ssh.host_key.file",
                    RotationBlock::FileChanged => "ssh.host_key.changed_file",
                    RotationBlock::StaleConfirmation => "ssh.host_key.stale",
                    RotationBlock::Storage => "ssh.host_key.storage",
                },
                guidance: "ssh.host_key.help",
            }),
            ConnectError::ChangedKey(fingerprint) => Some(BlockedKey {
                fingerprint: fingerprint.clone(),
                reason: "ssh.host_key.stale",
                guidance: "ssh.host_key.help",
            }),
            ConnectError::RevokedKey(fingerprint) => Some(BlockedKey {
                fingerprint: fingerprint.clone(),
                reason: "ssh.host_key.revoked_reason",
                guidance: "ssh.host_key.revoked_help",
            }),
            _ => None,
        };
    }

    fn login_key(&self, prompt: &Prompt) -> Option<LoginKey> {
        match prompt {
            Prompt::Passphrase { .. } => self.identity.clone(),
            Prompt::Password {
                second_factor: false,
                ..
            } => Some(LoginKey::new(
                self.request.profile?,
                &self.request.options,
                None,
                None,
            )),
            _ => None,
        }
    }

    fn notify(&self, cx: &mut Context<Self>) {
        let _ = self.owner.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn event(
        &mut self,
        event: LoginEvent,
        initial: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, LoginEvent::Stage(Stage::Resolve))
            && !self.attach_quick_connect(win, cx)
        {
            return;
        }
        match event {
            LoginEvent::EncryptedKey(id) => {
                self.identity = Some(LoginKey::identity(id));
            }
            LoginEvent::Stage(stage) => {
                self.stage = stage;
                self.progress.push(stage);
            }
            LoginEvent::Methods {
                password,
                key,
                interactive,
            } => {
                self.choices = Choices {
                    password,
                    key,
                    interactive,
                    known: true,
                };
            }
            LoginEvent::Accepted(method, fingerprint) => {
                if !matches!(method, AuthMethod::Password | AuthMethod::Key(_)) {
                    self.secret = None;
                    self.previous = None;
                }
                self.accepted = Some((method, fingerprint));
            }
            LoginEvent::Prompt(prompt, reply) => {
                if matches!(
                    prompt,
                    Prompt::Password {
                        second_factor: false,
                        ..
                    } | Prompt::Passphrase { .. }
                ) {
                    // A rejected key must never be saved as the successful password.
                    self.secret = None;
                    self.migrating = None;
                    if matches!(prompt, Prompt::Password { .. }) && self.identity.take().is_some() {
                        self.previous = None;
                    }
                    self.scope = Lifetime::Once;
                }
                let key = self.login_key(&prompt);
                let count = match &prompt {
                    Prompt::Password { .. }
                    | Prompt::Passphrase { .. }
                    | Prompt::UnlockVault(_) => 1,
                    Prompt::Challenge { prompts, .. } => prompts.len(),
                    _ => 0,
                };
                let inputs = (0..count)
                    .map(|_| cx.new(|cx| InputState::new(win, cx).masked(true)))
                    .collect::<Vec<_>>();
                for field in &inputs {
                    cx.subscribe_in(field, win, |a, field, event: &InputEvent, win, cx| {
                        if matches!(event, InputEvent::PressEnter { .. })
                            && let Some(question) = &a.pending
                            && let Some(index) = question.inputs.iter().position(|f| f == field)
                        {
                            if let Some(next) = question.inputs.get(index + 1) {
                                next.update(cx, |f, cx| f.focus(win, cx));
                            } else {
                                a.submit(cx);
                            }
                        }
                    })
                    .detach();
                }
                let lookup = key.filter(|k| {
                    initial || self.identity.is_some() && self.previous.as_ref() != Some(k)
                });
                let checking = lookup.is_some();
                if let Some(lookup) = lookup {
                    // Older builds stored key passphrases under the profile and path.
                    // Only look up that exact record; migrate after verified sign-in.
                    let old = match &prompt {
                        Prompt::Passphrase {
                            path,
                            fingerprint: Some(fp),
                        } => self.request.profile.map(|id| {
                            LoginKey::new(id, &self.request.options, Some(path), Some(fp))
                        }),
                        _ => None,
                    };
                    let task = cx.background_spawn(async move {
                        if let Some(value) = lookup.load() {
                            return Some((lookup, value, None));
                        }
                        let legacy = old?;
                        let (scope, value) = legacy.load_scoped()?;
                        Some((lookup, value, Some((legacy, scope))))
                    });
                    let sender = reply.clone();
                    cx.spawn_in(win, async move |owner, cx| {
                        let found = task.await;
                        let _ = owner.update_in(cx, |a, win, cx| {
                            let Some(question) = &mut a.pending else {
                                return;
                            };
                            if !question.reply.same_channel(&sender) {
                                return;
                            }
                            question.checking = false;
                            if let Some((lookup, secret, legacy)) = found {
                                a.previous = Some(lookup);
                                if let Some((old, scope)) = legacy {
                                    a.migrating = Some(old);
                                    a.secret = Some(Remember {
                                        scope,
                                        secret: secret.clone(),
                                    });
                                }
                                a.reply(Answer::Secret(secret), cx);
                            } else {
                                a.focus_question(win, cx);
                                a.notify(cx);
                            }
                        });
                    })
                    .detach();
                }
                self.pending = Some(Question {
                    verified: false,
                    prompt,
                    reply,
                    inputs,
                    checking,
                });
                self.focus_question(win, cx);
            }
        }
        self.notify(cx);
    }

    // Never flash a password dialog or steal keyboard focus while checking
    // the local credential store. Only a cache miss needs an answer.
    fn question(&self) -> Option<&Question> {
        self.pending.as_ref().filter(|q| !q.checking)
    }

    fn focus_question(&self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.question().and_then(|q| q.inputs.first())
            && self
                .owner
                .upgrade()
                .is_some_and(|w| w.read(cx).active == self.id)
            && !win.has_active_dialog(cx)
        {
            field.update(cx, |f, cx| f.focus(win, cx));
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(question) = self.question() else {
            return;
        };
        let answer = match question.prompt {
            Prompt::AddToAgent { .. }
            | Prompt::AgentAddFailed
            | Prompt::Host { .. }
            | Prompt::ReplaceHost { .. }
            | Prompt::Choose(_) => return,
            Prompt::Challenge { .. } => Answer::Responses(Zeroizing::new(
                question
                    .inputs
                    .iter()
                    .map(|f| f.read(cx).value().to_string())
                    .collect(),
            )),
            _ => {
                let secret = Zeroizing::new(question.inputs[0].read(cx).value().to_string());
                if secret.is_empty() {
                    return;
                }
                if !matches!(
                    question.prompt,
                    Prompt::UnlockVault(_)
                        | Prompt::Password {
                            second_factor: true,
                            ..
                        }
                ) {
                    self.previous = None;
                    self.secret = Some(Remember {
                        scope: self.scope,
                        secret: secret.clone(),
                    });
                }
                Answer::Secret(secret)
            }
        };
        self.reply(answer, cx);
    }

    fn reply(&mut self, answer: Answer, cx: &mut Context<Self>) {
        if let Some(q) = self.pending.take() {
            let _ = q.reply.try_send(answer);
        }
        self.notify(cx);
    }

    fn can_change_method(&self) -> bool {
        if self.request.storage.is_some() {
            return false;
        }
        // A dropped transport can interrupt any stage, even a password prompt.
        // Offer alternate credentials only for actual authentication failures.
        match self.problem {
            Some(key) => matches!(
                key,
                "ssh.error.no_keys"
                    | "ssh.error.unlock"
                    | "ssh.error.key"
                    | "ssh.error.rejected_key"
                    | "ssh.error.rejected_password"
                    | "ssh.error.factor"
                    | "ssh.auth_failed"
            ),
            None => self.question().is_some_and(|q| {
                !matches!(q.prompt, Prompt::Host { .. } | Prompt::ReplaceHost { .. })
            }),
        }
    }

    fn pick_key(&self, win: &mut Window, cx: &mut Context<Self>) {
        // A late platform response must not restart a different login or a
        // prompt that has since been answered, cancelled or superseded.
        let started = self.started;
        let problem = self.problem;
        let pending = self.question().map(|question| question.reply.downgrade());
        super::key_picker::pick(win, cx, move |a, result, win, cx| {
            if a.started != started || a.problem != problem || !a.can_change_method() {
                return;
            }
            if let Some(sender) = pending
                && !sender.upgrade().is_some_and(|sender| {
                    a.question().is_some_and(|q| q.reply.same_channel(&sender))
                })
            {
                return;
            }
            match result {
                Ok(path) => a.retry(AuthMethod::Key(path), win, cx),
                Err(error) => {
                    a.retry_error = Some(error);
                    cx.notify();
                }
            }
        });
    }

    fn toggle_saved_keys(&mut self, cx: &mut Context<Self>) {
        self.saved_keys = if matches!(self.saved_keys, SavedKeys::Closed) {
            let job = cx.background_spawn(async { profiles::keyring::choices() });
            let task = cx.spawn(async move |owner, cx| {
                let keys = job.await;
                let _ = owner.update(cx, |a, cx| {
                    a.saved_keys = SavedKeys::Open(keys);
                    cx.notify();
                });
            });
            SavedKeys::Loading { _task: task }
        } else {
            SavedKeys::Closed
        };
        cx.notify();
    }

    fn retry(&mut self, method: AuthMethod, win: &mut Window, cx: &mut Context<Self>) {
        let user = self.user.read(cx).value().trim().to_string();
        if user.is_empty() || user.contains(char::is_control) {
            self.retry_error = Some("ssh.profile.invalid_user");
            self.user.update(cx, |field, cx| field.focus(win, cx));
            cx.notify();
            return;
        }
        if user != self.request.options.user {
            self.request.keys.clear();
            self.request.prefs.last_identity = None;
        }
        if self.request.method != method || user != self.request.options.user {
            self.previous = None;
        }
        self.request.options.user = user;
        self.request.method = method;
        self.run(false, win, cx);
        self.notify(cx);
    }

    fn cancel(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.worker = None;
        self.tick = None;
        self.pending = None;
        self.secret = None;
        let id = self.id;
        let entity = cx.entity_id();
        let _ = self.owner.update(cx, |w, cx| {
            if let Some(slot) = w.files.get_mut(&id)
                && slot
                    .attempt
                    .as_ref()
                    .is_some_and(|a| a.entity_id() == entity)
            {
                slot.attempt = None;
                if self.replacing
                    && self.problem.is_none()
                    && let Some(shell) = &slot.shell
                {
                    shell.update(cx, |s, cx| {
                        s.record_ssh_retry(terminal::ssh_log::Retry::Cancelled, cx)
                    });
                }
                if !self.replacing {
                    if w.files.len() == 1 && !enabled(Plugin::Files) {
                        w.files.remove(&id);
                        w.reset_empty_window(win, cx);
                    } else if w.files.len() == 1 {
                        w.add_files(id, w.local.clone(), win, cx);
                    } else {
                        w.close_tab(id, win, cx);
                    }
                }
                win.focus(&w.focus, cx);
                cx.notify();
            }
        });
    }

    fn finish(&mut self, mut opened: Opened, win: &mut Window, cx: &mut Context<Self>) {
        opened.diagnostics.steps = self.progress.clone();
        opened.diagnostics.credential = self.previous.take();
        let owner = self.owner.clone();
        let entity = cx.entity_id();
        let id = self.id;
        let mut req = self.request.clone();
        let save = self.save;
        let accepted = self.accepted.take();
        let identity = self.identity.take();
        let migrating = self.migrating.take();
        let secret = self.secret.take();
        // Keep disk and OS credential writes off the UI thread. A successful
        // connection remains usable even if persisting its preferences fails.
        let job = cx.background_spawn(async move {
            let mut warning = None;
            if let Some((method, fingerprint)) = accepted {
                if save {
                    match req.remember(&method, fingerprint.clone()) {
                        Ok(profile) => req.profile = Some(profile),
                        Err(error) => warning = Some(error),
                    }
                }
                if req.original.effective_user() != req.options.user && (!save || warning.is_some())
                {
                    req.profile = None;
                }
                if let Some(secret) = secret
                    && secret.scope != Lifetime::Once
                {
                    match secret.persist(&req, &method, identity, migrating) {
                        Ok(binding) => opened.diagnostics.credential = Some(binding),
                        Err(error) => warning = Some(error),
                    }
                }
            }
            (req, warning, opened)
        });
        cx.spawn_in(win, async move |_, cx| {
            let (req, warning, opened) = job.await;
            let _ = owner.update_in(cx, |w, win, cx| {
                if !w
                    .files
                    .get(&id)
                    .and_then(|s| s.attempt.as_ref())
                    .is_some_and(|a| a.entity_id() == entity)
                {
                    return;
                }
                w.install_session(id, req, opened, win, cx);
                if let Some(error) = warning {
                    w.notice = Some(label(error));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn edit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let id = self.id;
        let mode = self.request.prefs.mode.unwrap_or_default();
        let _ = self.owner.update(cx, |w, cx| {
            let form = Manager::open(w, Some(id), None, win, cx);
            form.update(cx, |m, cx| m.edit_request(&self.request, mode, win, cx));
        });
    }
}

impl Request {
    fn remember(
        &self,
        method: &AuthMethod,
        fingerprint: Option<String>,
    ) -> Result<u64, &'static str> {
        let path =
            settings::config_file("ssh-profiles.json").map_err(|_| "ssh.profile.write_error")?;
        let data = catalog::load(&path).map_err(|_| "ssh.profile.read_error")?;
        let mut profile = self.original.clone();
        if let Some(id) = self.profile {
            if data.profile(id) != Some(&profile) {
                return Err("ssh.profile.conflict");
            }
        } else {
            profile.id = data.new_id();
            if profile.name.is_empty() {
                profile.name = self.title();
            }
        }
        profile.user.clone_from(&self.options.user);
        profile.private_key.clear();
        profile.agent = Some(
            match method {
                AuthMethod::Auto | AuthMethod::PublicKey | AuthMethod::PreferInteractive => {
                    return Err("ssh.profile.invalid_user");
                }
                AuthMethod::Agent(Agent::OpenSsh) => "ssh_agent",
                AuthMethod::Agent(Agent::Pageant) => "ssh_pageant",
                AuthMethod::Password => "ssh_only_password",
                AuthMethod::Key(path) => {
                    profile.private_key = path.to_string_lossy().to_string();
                    "ssh_only_key"
                }
                AuthMethod::Interactive => "ssh_interactive",
                AuthMethod::Name => "ssh_only_name",
            }
            .into(),
        );
        profile.prefs.last_identity = fingerprint;
        let id = profile.id;
        let mut next = data.clone();
        next.save_profile(profile)?;
        catalog::save(&path, &data, next)?;
        Ok(id)
    }
}

impl Opened {
    fn connect(
        req: &mut Request,
        events: async_channel::Sender<LoginEvent>,
    ) -> Result<Self, ConnectError> {
        req.prepare_plugins()
            .map_err(|why| ConnectError::Rejected(why.into()))?;
        if let Some(storage) = req.storage.take() {
            let _ = events.send_blocking(LoginEvent::Stage(Stage::Files));
            return Ok(Self {
                connection: None,
                files: Some(storage.connect(req.credentials.take())?),
                terminal: None,
                diagnostics: Default::default(),
            });
        }
        let guide = Guide {
            managed: profiles::keyring::identities(),
            host: req.options.host.clone(),
            method: req.method.clone(),
            keys: std::mem::take(&mut req.keys),
            preferred: req.prefs.last_identity.clone(),
            events: events.clone(),
        };
        let transport = itinavis_ssh::Transport {
            connect_timeout_secs: req.prefs.connect_timeout_secs,
            keepalive_secs: req.prefs.keepalive_secs,
            keepalive_max: req.prefs.keepalive_max.and_then(|n| u8::try_from(n).ok()),
            nodelay: req.prefs.nodelay,
            compression: req.prefs.compression,
            address_family: req.prefs.address_family,
            forwards: &req.prefs.forwards,
        };
        let connection = Connection::open_with_transport(
            req.options.clone(),
            req.via.as_ref(),
            Some(guide),
            transport,
        )?;
        let mode = req.prefs.mode.unwrap_or_default();
        let terminal = if mode != Mode::Files {
            events
                .send_blocking(LoginEvent::Stage(Stage::Terminal))
                .map_err(|_| ConnectError::Cancelled)?;
            Some(channels::Channels::terminal(&connection, &req.prefs))
        } else {
            None
        };
        let files = if mode != Mode::Terminal {
            events
                .send_blocking(LoginEvent::Stage(Stage::Files))
                .map_err(|_| ConnectError::Cancelled)?;
            Some(connection.files())
        } else {
            None
        };
        let (files, terminal, warning) = match (files, terminal) {
            (Some(Ok(f)), Some(Err(e))) => (Some(f), None, Some(problem(&e, Stage::Terminal))),
            (Some(Err(e)), Some(Ok(t))) => (None, Some(t), Some(problem(&e, Stage::Files))),
            (f, t) => (f.transpose()?, t.transpose()?, None),
        };
        Ok(Self {
            connection: Some(connection),
            files,
            terminal,
            diagnostics: Diagnostics {
                unavailable: warning,
                ..Default::default()
            },
        })
    }
}

fn problem(error: &ConnectError, stage: Stage) -> &'static str {
    match error {
        ConnectError::ChangedKey(_) | ConnectError::BlockedRotation { .. } => {
            "ssh.host_key.changed"
        }
        ConnectError::RevokedKey(_) => "ssh.host_key.revoked",
        ConnectError::Cancelled => "ssh.status.cancelled",
        ConnectError::NoIdentity => "ssh.error.no_keys",
        ConnectError::UnlockKey => "ssh.error.unlock",
        ConnectError::Keys(_) if stage == Stage::HostKey => "ssh.error.host",
        ConnectError::KeyUnavailable => "ssh.error.key",
        ConnectError::Keys(_) if matches!(stage, Stage::Key | Stage::Agent) => "ssh.error.key",
        ConnectError::Authentication => match stage {
            Stage::Key | Stage::Agent => "ssh.error.rejected_key",
            Stage::Password => "ssh.error.rejected_password",
            Stage::Interactive | Stage::SecondFactor => "ssh.error.factor",
            _ => "ssh.auth_failed",
        },
        ConnectError::Rejected(reason) if reason == "plugins.unavailable" => "plugins.unavailable",
        ConnectError::Rejected(reason) if reason == "PTY" => "ssh.error.pty",
        ConnectError::Rejected(reason) if reason == "shell" => "ssh.error.shell",
        ConnectError::Rejected(reason) if reason == "SFTP" => "ssh.error.files",
        ConnectError::Sftp(_) => "ssh.error.files",
        ConnectError::LocalForward(_) => "ssh.forward.local_error",
        ConnectError::RemoteForward(_) => "ssh.forward.remote_error",
        ConnectError::InvalidForward(_) => "ssh.forward.invalid",
        ConnectError::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => "ssh.error.timeout",
        ConnectError::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            "ssh.error.refused"
        }
        _ => match stage {
            Stage::Gateway => "ssh.error.gateway",
            Stage::Resolve => "ssh.error.dns",
            Stage::Network => "ssh.error.network",
            Stage::Handshake => "ssh.error.handshake",
            Stage::HostKey => "ssh.error.host",
            Stage::Terminal => "ssh.error.shell",
            Stage::Files => "ssh.error.files",
            _ => "ssh.connection_error",
        },
    }
}
