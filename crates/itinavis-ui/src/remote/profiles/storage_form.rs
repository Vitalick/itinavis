use super::*;
use itinavis_storage::{Credentials, S3Profile};

pub(super) fn available_kinds() -> impl Iterator<Item = &'static str> {
    SshChannels::current()
        .any()
        .then_some("storage.ssh")
        .into_iter()
        .chain(
            [
                (Plugin::S3, "storage.s3"),
                (Plugin::Rclone, "storage.rclone"),
                (Plugin::WebDav, "storage.dav"),
                (Plugin::Http, "storage.http"),
                (Plugin::Ftp, "storage.ftp"),
            ]
            .into_iter()
            .filter_map(|(plugin, key)| enabled(plugin).then_some(key)),
        )
}

pub(super) struct StorageForm {
    pub kind: Picker,
    pub auth: Picker,
    pub bucket: Field,
    pub region: Field,
    pub prefix: Field,
    pub endpoint: Field,
    pub profile: Field,
    pub token: Field,
    pub access: Field,
    pub secret: Field,
    pub web_user: Field,
    pub web_password: Field,
    pub path_style: bool,
    pub read_only: bool,
    pub testing: bool,
    pub result: Option<String>,
    pub generation: u64,
}

impl StorageForm {
    pub fn new(win: &mut Window, cx: &mut Context<Manager>) -> Self {
        let picker = |keys: Vec<_>, win: &mut Window, cx: &mut Context<Manager>| {
            cx.new(|cx| {
                let selected = (!keys.is_empty()).then(|| IndexPath::new(0));
                SelectState::new(
                    keys.into_iter().map(Choice).collect::<Vec<_>>(),
                    selected,
                    win,
                    cx,
                )
            })
        };
        Self {
            kind: picker(available_kinds().collect(), win, cx),
            auth: picker(
                vec![
                    "s3.credentials.env",
                    "s3.credentials.profile",
                    "s3.credentials.manual",
                    "s3.credentials.public",
                ],
                win,
                cx,
            ),
            bucket: cx.new(|cx| InputState::new(win, cx)),
            region: cx.new(|cx| InputState::new(win, cx).default_value("us-east-1")),
            prefix: cx.new(|cx| InputState::new(win, cx)),
            endpoint: cx.new(|cx| InputState::new(win, cx).placeholder(label("s3.endpoint_hint"))),
            profile: cx.new(|cx| InputState::new(win, cx)),
            access: cx.new(|cx| InputState::new(win, cx).masked(true)),
            secret: cx.new(|cx| InputState::new(win, cx).masked(true)),
            web_user: cx.new(|cx| InputState::new(win, cx)),
            web_password: cx.new(|cx| InputState::new(win, cx).masked(true)),
            token: cx.new(|cx| InputState::new(win, cx).masked(true)),
            path_style: false,
            read_only: false,
            testing: false,
            result: None,
            generation: 0,
        }
    }

    pub fn reset_test(&mut self) {
        self.result = None;
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn select(
        &mut self,
        storage: Option<&Storage>,
        win: &mut Window,
        cx: &mut Context<Manager>,
    ) {
        self.reset_test();
        let mut settings = S3Profile {
            region: "us-east-1".into(),
            ..Default::default()
        };
        let mut auth = "s3.credentials.env";
        let kind = match storage {
            Some(Storage::S3 { settings: s, ask }) => {
                settings = s.clone();
                auth = if *ask {
                    "s3.credentials.manual"
                } else if s.anonymous {
                    "s3.credentials.public"
                } else if !s.profile.is_empty() {
                    "s3.credentials.profile"
                } else {
                    "s3.credentials.env"
                };
                "storage.s3"
            }
            Some(Storage::Rclone { remote, root }) => {
                settings.bucket = remote.clone();
                settings.prefix = root.clone();
                "storage.rclone"
            }
            Some(Storage::Web {
                url,
                collection,
                read_only,
                ..
            }) => {
                settings.bucket = url.clone();
                settings.read_only = *read_only;
                if *collection {
                    "storage.dav"
                } else {
                    "storage.http"
                }
            }
            Some(Storage::Ftp { url, .. }) => {
                settings.bucket = url.clone();
                "storage.ftp"
            }
            None | Some(Storage::Unavailable(_)) => {
                available_kinds().next().unwrap_or("storage.ssh")
            }
        };
        self.path_style = settings.path_style;
        self.read_only = settings.read_only;
        for (f, v) in [(&self.kind, kind), (&self.auth, auth)] {
            f.update(cx, |field, cx| field.set_selected_value(&v, win, cx));
        }
        for (f, v) in [
            (&self.bucket, settings.bucket),
            (&self.prefix, settings.prefix),
            (&self.region, settings.region),
            (&self.endpoint, settings.endpoint),
            (&self.profile, settings.profile),
            (&self.access, String::new()),
            (&self.secret, String::new()),
            (&self.token, String::new()),
            (&self.web_password, String::new()),
            (
                &self.web_user,
                match storage {
                    Some(Storage::Web { user, .. } | Storage::Ftp { user, .. }) => user.clone(),
                    _ => String::new(),
                },
            ),
        ] {
            f.update(cx, |field, cx| field.set_value(v, win, cx));
        }
    }

    pub fn settings(&self, cx: &App) -> Option<Storage> {
        let kind = value(&self.kind, cx);
        let mut prefix = self.prefix.read(cx).value().to_string();
        let mut bucket = text(&self.bucket, cx);
        if kind == "storage.ftp" {
            return Some(Storage::Ftp {
                url: bucket,
                user: text(&self.web_user, cx),
            });
        }
        if matches!(kind, "storage.dav" | "storage.http") {
            return Some(Storage::Web {
                url: bucket,
                user: text(&self.web_user, cx),
                collection: kind == "storage.dav",
                read_only: self.read_only || kind == "storage.http",
            });
        }
        if kind == "storage.rclone" {
            return Some(Storage::Rclone {
                remote: bucket,
                root: prefix,
            });
        }
        if kind != "storage.s3" {
            return None;
        }
        if let Some(uri) = bucket.strip_prefix("s3://") {
            let (b, p) = uri.split_once('/').unwrap_or((uri, ""));
            if prefix.is_empty() || p.is_empty() {
                if prefix.is_empty() {
                    prefix = p.to_owned();
                }
                bucket = b.to_owned();
            }
        }
        let auth = value(&self.auth, cx);
        Some(Storage::S3 {
            settings: S3Profile {
                endpoint: text(&self.endpoint, cx),
                region: text(&self.region, cx),
                bucket,
                prefix,
                path_style: self.path_style,
                read_only: self.read_only,
                anonymous: auth == "s3.credentials.public",
                profile: if auth == "s3.credentials.profile" {
                    text(&self.profile, cx)
                } else {
                    String::new()
                },
            },
            ask: auth == "s3.credentials.manual",
        })
    }

    pub fn credentials(&self, cx: &App) -> Result<Option<Login>, &'static str> {
        if matches!(
            value(&self.kind, cx),
            "storage.dav" | "storage.http" | "storage.ftp"
        ) {
            let password = self.web_password.read(cx).value();
            if text(&self.web_user, cx).is_empty() {
                return if password.is_empty() {
                    Ok(None)
                } else {
                    Err("web.invalid")
                };
            }
            return Ok(Some(Login::Web(zeroize::Zeroizing::new(
                password.to_string(),
            ))));
        }
        if value(&self.kind, cx) != "storage.s3" {
            return Ok(None);
        }
        match value(&self.auth, cx) {
            "s3.credentials.profile" if text(&self.profile, cx).is_empty() => {
                Err("s3.credentials.keys_needed")
            }
            "s3.credentials.manual" => {
                let token = self.token.read(cx).value();
                Credentials::new(
                    &self.access.read(cx).value(),
                    &self.secret.read(cx).value(),
                    (!token.is_empty()).then_some(token.as_ref()),
                )
                .map(|c| Some(Login::S3(c)))
                .map_err(|_| "s3.credentials.keys_needed")
            }
            _ => Ok(None),
        }
    }
}

impl Request {
    fn needs_storage_login(&self) -> bool {
        self.credentials.is_none()
            && match &self.storage {
                Some(Storage::S3 { ask: true, .. }) => true,
                Some(Storage::Web { user, .. } | Storage::Ftp { user, .. }) => !user.is_empty(),
                _ => false,
            }
    }
}

impl Workspace {
    pub(in crate::remote) fn queue_saved_requests(
        &mut self,
        requests: Vec<Request>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !requests.iter().any(Request::needs_storage_login) {
            self.queue_connections(requests, win, cx);
            return;
        }
        let owner = cx.weak_entity();
        let store = self.server_store.get(cx);
        win.defer(cx, move |win, cx| {
            Manager::queue_profiles(owner, store, requests, win, cx)
        });
    }
}

impl Manager {
    // Buttons on saved profiles bypass the editor. Resolve manual storage logins
    // before submitting the batch, keeping each secret bound to its own endpoint.
    pub(super) fn queue_profiles(
        owner: WeakEntity<Workspace>,
        store: Entity<Store>,
        mut requests: Vec<Request>,
        win: &mut Window,
        cx: &mut App,
    ) {
        // Check the whole selection before asking for a single credential.
        if let Err(key) = requests.iter_mut().try_for_each(Request::prepare_plugins) {
            let _ = owner.update(cx, |w, cx| {
                w.notice = Some(label(key));
                cx.notify();
            });
            return;
        }
        let Some(index) = requests.iter().position(Request::needs_storage_login) else {
            let _ = owner.update(cx, |w, cx| w.queue_connections(requests, win, cx));
            return;
        };
        let request = &requests[index];
        let target = request
            .restored
            .then_some((request.anchor, request.replace));
        let show_waiting = move |owner: &WeakEntity<Workspace>, waiting: bool, cx: &mut App| {
            if let Some((id, Some(pane))) = target {
                let _ = owner.update(cx, |w, cx| {
                    if let Some(slot) = w.files.get(&id).filter(|s| s.pane.entity_id() == pane) {
                        slot.set_resume_state(waiting.then_some(tabs::TabState::Waiting), cx);
                    }
                });
            }
        };
        show_waiting(&owner, true, cx);
        let title = request.original.name.clone();
        let form =
            cx.new(|cx| Self::new(owner.clone(), store.clone(), request.anchor, false, win, cx));
        let focus = form.update(cx, |m, cx| {
            // On restore the sidebar store may still be loading. Populate the
            // form from this request and revalidate against the store on OK.
            m.fill_profile(Some(request.original.clone()), win, cx);
            m.page = Page::Credentials;
            if matches!(request.storage, Some(Storage::S3 { .. })) {
                m.storage.access.clone()
            } else {
                m.storage.web_password.clone()
            }
        });
        let pending = cx.new(|_| requests);
        win.on_next_frame(move |win, cx| focus.update(cx, |f, cx| f.focus(win, cx)));
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let form = form.clone();
            let pending = pending.clone();
            let owner = owner.clone();
            let closing = owner.clone();
            let store = store.clone();
            dialog
                .confirm()
                .title(title.clone())
                .footer(buttons("ssh.login"))
                .child(form.clone())
                .on_close(move |_, _, cx| show_waiting(&closing, false, cx))
                .on_ok(move |_, win, cx| {
                    let Some(credentials) = form.update(cx, |m, cx| {
                        let original = &pending.read(cx)[index].original;
                        if !m.valid_access(cx)
                            || m.storage.settings(cx) != original.storage
                            || store.read(cx).data.profile(original.id) != Some(original)
                        {
                            m.error = Some("vault.changed");
                            cx.notify();
                            return None;
                        }
                        match m.storage.credentials(cx) {
                            Ok(credentials) => credentials,
                            Err(key) => {
                                m.error = Some(key);
                                cx.notify();
                                None
                            }
                        }
                    }) else {
                        return false;
                    };
                    let mut requests = pending.update(cx, |requests, _| std::mem::take(requests));
                    requests[index].credentials = Some(credentials);
                    let store = store.clone();
                    let owner = owner.clone();
                    win.defer(cx, move |win, cx| {
                        Self::queue_profiles(owner, store, requests, win, cx)
                    });
                    true
                })
        });
    }

    pub(super) fn credentials_form(&self, cx: &Context<Self>) -> Div {
        let form = &self.storage;
        let mut rows = div()
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .child(self.profile(cx).caption());
        let fields = if value(&form.kind, cx) == "storage.s3" {
            vec![
                ("s3.credentials.access", &form.access),
                ("s3.credentials.secret", &form.secret),
                ("s3.credentials.token", &form.token),
            ]
        } else {
            vec![("ssh.password", &form.web_password)]
        };
        for (key, field) in fields {
            rows = rows
                .child(label(key))
                .child(Input::new(field).id(key).small().aria_label(label(key)));
        }
        rows.child(self.vault_bar(self.store.read(cx).busy, cx))
    }

    pub(super) fn check_storage(&mut self, cx: &mut Context<Self>) {
        if !self.valid_access(cx) {
            self.error = Some("vault.changed");
            cx.notify();
            return;
        }
        if self.storage.testing {
            return;
        }
        let Some(s) = self.storage.settings(cx) else {
            return;
        };
        if let Some(key) = s.disabled_reason() {
            self.error = Some(key);
            cx.notify();
            return;
        }
        let credentials = match s.validate().and_then(|_| self.storage.credentials(cx)) {
            Ok(c) => c,
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                return;
            }
        };
        self.error = None;
        let generation = self.storage.generation;
        self.storage.testing = true;
        self.storage.result = None;
        let job = cx.background_spawn(async move {
            let folder = s.connect(credentials)?;
            folder.source.list_page(&folder.path, None).map(|_| ())
        });
        cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = owner.update(cx, |m, cx| {
                m.storage.testing = false;
                if generation == m.storage.generation {
                    m.storage.result = Some(match result {
                        Ok(()) => label("storage.ok"),
                        Err(e) => format!("{} · {e}", label("ssh.connection_error")),
                    });
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
