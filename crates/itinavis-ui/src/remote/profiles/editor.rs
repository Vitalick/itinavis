use super::*;
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_ui_components::ButtonGroup;
use itinavis_ui_components::DropdownMenu;

fn optional(field: &Field, cx: &App) -> Option<String> {
    let path = text(field, cx);
    (!path.is_empty()).then_some(path)
}

impl Manager {
    pub(super) fn set_prefs(&mut self, p: &Preferences, win: &mut Window, cx: &mut Context<Self>) {
        self.double_click = p.double_click;
        self.appearance.load(p, win, cx);
        self.forwards = p
            .forwards
            .iter()
            .map(|f| network::Forward::load(f, win, cx))
            .collect();
        for (f, s) in [
            (&self.description, &p.description),
            (&self.local, &p.local_dir),
            (&self.remote, &p.remote_dir),
        ] {
            f.update(cx, |f, cx| {
                f.set_value(s.clone().unwrap_or_default(), win, cx)
            });
        }
        for (field, n) in [
            (&self.cols, p.cols),
            (&self.rows, p.rows),
            (&self.scrollback, p.scrollback),
            (&self.keepalive, p.keepalive_secs),
            (&self.timeout, p.connect_timeout_secs),
        ] {
            let value = n.map(|n| n.to_string()).unwrap_or_default();
            field.update(cx, |f, cx| f.set_value(value, win, cx));
        }
        let mode = match p.mode {
            Some(Mode::Files) => "server.layout.files",
            Some(Mode::Terminal) => "server.layout.terminal",
            Some(Mode::Both) => "server.layout.both",
            None => "server.inherit",
        };
        let view = match p.view {
            Some(FileView::Detail) => "server.layout.detail",
            Some(FileView::Brief) => "server.layout.brief",
            Some(FileView::Tree) => "navigation.mode.tree",
            Some(FileView::Columns) => "navigation.mode.columns",
            None => "server.inherit",
        };
        let scheme = p.scheme().map_or("server.inherit", Scheme::key);
        for (field, key) in [
            (&self.scheme, scheme),
            (
                &self.emulation,
                p.emulation.map_or("server.inherit", Emulation::term),
            ),
            (&self.mode, mode),
            (&self.view, view),
        ] {
            field.update(cx, |f, cx| f.set_selected_value(&key, win, cx));
        }
    }

    fn prefs(&self, cx: &App) -> Preferences {
        // Only a blank field means inheritance. Malformed input must fail
        // profile validation instead of silently resetting a saved override.
        let number = |f| optional(f, cx).map(|v| v.parse().unwrap_or(u32::MAX));
        Preferences {
            description: optional(&self.description, cx),
            local_dir: optional(&self.local, cx),
            remote_dir: optional(&self.remote, cx),
            cols: number(&self.cols),
            rows: number(&self.rows),
            scrollback: number(&self.scrollback),
            connect_timeout_secs: number(&self.timeout),
            keepalive_secs: number(&self.keepalive),
            forwards: self.forwards.iter().map(|f| f.draft(cx)).collect(),
            emulation: Emulation::ALL
                .into_iter()
                .find(|e| e.term() == value(&self.emulation, cx)),
            double_click: self.double_click,
            mode: match value(&self.mode, cx) {
                "server.layout.files" => Some(Mode::Files),
                "server.layout.terminal" => Some(Mode::Terminal),
                "server.layout.both" => Some(Mode::Both),
                _ => None,
            },
            view: match value(&self.view, cx) {
                "server.layout.detail" => Some(FileView::Detail),
                "server.layout.brief" => Some(FileView::Brief),
                "navigation.mode.tree" => Some(FileView::Tree),
                "navigation.mode.columns" => Some(FileView::Columns),
                _ => None,
            },
            ..self.appearance.draft(value(&self.scheme, cx), cx)
        }
    }

    pub(super) fn profile(&self, cx: &App) -> Profile {
        let storage = self.storage.settings(cx);
        let ssh = storage.is_none();
        let mut profile = Profile {
            storage,
            id: self
                .selected
                .unwrap_or_else(|| self.store.read(cx).data.new_id()),
            name: text(&self.name, cx),
            group: text(&self.group, cx),
            favorite: self.favorite,
            host: if ssh {
                text(&self.host, cx)
            } else {
                String::new()
            },
            port: if ssh {
                text(&self.port, cx).parse().unwrap_or(0)
            } else {
                0
            },
            user: if ssh {
                text(&self.user, cx)
            } else {
                String::new()
            },
            agent: (ssh && value(&self.authentication, cx) != "ssh_password_key")
                .then(|| value(&self.authentication, cx).to_owned()),
            private_key: if ssh
                && matches!(
                    value(&self.authentication, cx),
                    "ssh_password_key" | "ssh_only_key"
                ) {
                text(&self.key, cx)
            } else {
                String::new()
            },
            prefs: self.prefs(cx),
        };
        if let Some(original) = self
            .selected
            .and_then(|id| self.store.read(cx).data.profile(id))
            && profile.same_endpoint(original)
            && original.agent == profile.agent
            && original.private_key == profile.private_key
        {
            profile
                .prefs
                .last_identity
                .clone_from(&original.prefs.last_identity);
        }
        profile
    }

    pub(super) fn use_key(&mut self, key: String, win: &mut Window, cx: &mut Context<Self>) {
        let method = if key.is_empty() {
            "ssh_password_key"
        } else {
            "ssh_only_key"
        };
        self.managed_key_name = None;
        self.key.update(cx, |f, cx| f.set_value(key, win, cx));
        self.password.update(cx, |f, cx| f.set_value("", win, cx));
        self.authentication
            .update(cx, |f, cx| f.set_selected_value(&method, win, cx));
        if self.page == Page::Batch {
            self.changes.insert("ssh.keyfile");
        }
        self.unlocked = None;
        self.error = None;
        cx.notify();
    }

    fn pick_key(&self, win: &mut Window, cx: &mut Context<Self>) {
        let target = (self.page, self.selected);
        key_picker::pick(win, cx, move |m, result, win, cx| {
            if target != (m.page, m.selected)
                || m.store.read(cx).busy
                || m.storage.settings(cx).is_some()
            {
                return;
            }
            match result {
                Ok(path) => m.use_key(path.to_string_lossy().into_owned(), win, cx),
                Err(error) => {
                    m.error = Some(error);
                    cx.notify();
                }
            }
        });
    }

    fn key_field(&self, busy: bool, cx: &Context<Self>) -> AnyElement {
        let id = text(&self.key, cx);
        if let Some(fingerprint) = id.strip_prefix(itinavis_ssh::MANAGED_PREFIX) {
            let name = self
                .managed_key_name
                .as_ref()
                .filter(|(key, _)| *key == id)
                .map_or_else(|| label("keyring.title"), |(_, name)| name.clone());
            return div()
                .id("ssh-assigned-key")
                .test_support()
                .flex()
                .items_center()
                .gap_1()
                .w_full()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(div().truncate().child(name))
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(fingerprint.to_owned()),
                        ),
                )
                .child(
                    Button::new("ssh-unassign-key")
                        .xsmall()
                        .ghost()
                        .label(label("keyring.detach"))
                        .tooltip(label("keyring.detach_hint"))
                        .disabled(busy)
                        .on_click(cx.listener(|m, _, win, cx| m.use_key(String::new(), win, cx))),
                )
                .into_any_element();
        }
        Input::new(&self.key)
            .id("keyfile")
            .aria_label(label("ssh.keyfile"))
            .small()
            .cleanable(true)
            .disabled(busy)
            .into_any_element()
    }

    fn key_sources(&self, busy: bool, cx: &Context<Self>) -> ButtonGroup {
        ButtonGroup::new("ssh-key-sources")
            .small()
            .disabled(busy)
            .child(
                Button::new("pick-key-file")
                    .label(label("ssh.credentials.pick_key"))
                    .on_click(cx.listener(|m, _, win, cx| m.pick_key(win, cx))),
            )
            .child(
                Button::new("pick-managed-key")
                    .label(label("keyring.title"))
                    .on_click(cx.listener(|m, _, win, cx| m.keyring(true, win, cx))),
            )
    }

    fn save(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(reason) = self.disabled_reason(cx) {
            self.error = Some(reason);
            cx.notify();
            return;
        }
        let mut next = self.store.read(cx).data.clone();
        let selection = match self.page {
            Page::Summary | Page::Credentials => return,
            Page::Batch => {
                self.preview(win, cx);
                return;
            }
            Page::Defaults => {
                next.defaults = self.prefs(cx);
                self.selected
            }
            Page::Account | Page::Options => {
                let profile = self.profile(cx);
                if matches!(&profile.storage,Some(Storage::S3{settings,..}) if value(&self.storage.auth,cx)=="s3.credentials.profile" && settings.profile.is_empty())
                {
                    self.error = Some("s3.credentials.keys_needed");
                    cx.notify();
                    return;
                }
                let id = profile.id;
                if let Err(key) = next.save_profile(profile) {
                    self.error = Some(key);
                    cx.notify();
                    return;
                }
                Some(id)
            }
        };
        self.persist(next, selection, win, cx);
    }

    fn preview(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let before = &self.store.read(cx).data;
        let mut next = before.clone();
        let patch = self.profile(cx);
        let mut lines = Vec::new();
        for p in &mut next.profiles {
            let selected = match &self.batch_folder {
                Some(folder) => p.storage.is_none() && tree::group_contains(folder, &p.group),
                None => self.store.read(cx).checked.contains(&p.id),
            };
            if selected && !p.unavailable() {
                let changes = apply_named_changes(p, &patch, &self.changes, |id| {
                    self.managed_key_name
                        .as_ref()
                        .filter(|(key, _)| key == id)
                        .map(|(_, name)| name)
                        .or_else(|| self.batch_key_names.get(std::path::Path::new(id)))
                        .cloned()
                });
                if !changes.is_empty() {
                    lines.push((
                        p.id,
                        format!("{} · {}\n{}", p.name, p.host, changes.join("\n")),
                    ));
                }
            }
        }
        if lines.is_empty() {
            self.error = Some("server.edit.no_changes");
            cx.notify();
            return;
        }
        if self.changes.contains("server.groups.title")
            && let Err(key) = next.ensure_group(&patch.group)
        {
            self.error = Some(key);
            cx.notify();
            return;
        }
        if let Err(key) = next.validate() {
            self.error = Some(key);
            cx.notify();
            return;
        }
        let owner = cx.weak_entity();
        let previous = before.clone();
        let checked = self.store.read(cx).checked.clone();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let next = next.clone();
            let previous = previous.clone();
            let checked = checked.clone();
            dialog
                .confirm()
                .title(label("server.preview"))
                .footer(buttons("common.apply"))
                .child(
                    div()
                        .id("batch-preview")
                        .max_h(rems(14.))
                        .overflow_y_scroll()
                        .text_sm()
                        .children(lines.iter().map(|(id, line)| {
                            div()
                                .id(("batch-change", *id as usize))
                                .test_support()
                                .role(Role::ListItem)
                                .aria_label(line.clone())
                                .py_1()
                                .child(line.clone())
                        })),
                )
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |m, cx| {
                        let store = m.store.read(cx);
                        if store.busy
                            || previous != store.data
                            || (m.batch_folder.is_none() && checked != store.checked)
                        {
                            m.error = Some("ssh.profile.conflict");
                            cx.notify();
                            return;
                        }
                        m.commit_catalog(
                            next.clone(),
                            m.selected,
                            if m.batch_folder.is_some() {
                                CatalogChange::Save
                            } else {
                                CatalogChange::Batch(checked.clone())
                            },
                            win,
                            cx,
                        );
                    });
                    true
                })
        });
    }

    fn group_picker(&self, cx: &Context<Self>) -> impl IntoElement {
        let field = self.group.clone();
        let store = self.store.clone();
        Button::new("pick-server-group")
            .small()
            .label(label("server.groups.choose"))
            .dropdown_caret(true)
            .disabled(self.store.read(cx).busy)
            .dropdown_menu(move |mut menu, _, cx| {
                let mut groups = store.read(cx).data.groups.clone();
                groups.sort_by_cached_key(|g| g.to_lowercase());
                let selected = text(&field, cx);
                for name in std::iter::once(String::new()).chain(groups) {
                    let field = field.clone();
                    let caption = if name.is_empty() {
                        label("server.groups.ungrouped")
                    } else {
                        name.clone()
                    };
                    menu = menu.item(
                        PopupMenuItem::new(caption)
                            .checked(selected == name)
                            .on_click(move |_, win, cx| {
                                field.update(cx, |v, cx| v.set_value(name.clone(), win, cx))
                            }),
                    );
                }
                menu
            })
    }

    pub(super) fn editor(&self, cx: &Context<Self>) -> AnyElement {
        if let Some(reason) = self.disabled_reason(cx) {
            return div()
                .flex_1()
                .p_3()
                .text_sm()
                .child(label(reason))
                .child(
                    Button::new("cancel")
                        .small()
                        .label(label("common.cancel"))
                        .on_click(cx.listener(|m, _, win, cx| m.close_form(win, cx))),
                )
                .into_any_element();
        }
        let store = self.store.read(cx);
        let busy = store.busy;
        let batch = self.page == Page::Batch;
        let defaults = self.page == Page::Defaults;
        let selected = self.selected.is_some();
        let input = |key: &'static str, field: &Field| {
            Input::new(field)
                .id(key)
                .small()
                .aria_label(label(key))
                .disabled(busy)
                .into_any_element()
        };
        let picker = |key: &'static str, field: &Picker| {
            itinavis_ui_components::ChoiceField::new(field, key, label(key))
                .disabled(busy)
                .into_any_element()
        };
        let row = |key: &'static str, control: AnyElement| {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .w(rems(8.))
                        .flex_shrink_0()
                        .when(batch, |d| {
                            d.child(
                                Checkbox::new(SharedString::from(format!("change-{key}")))
                                    .checked(self.changes.contains(key))
                                    .label(label(key))
                                    .on_change(cx.listener(move |m, checked, _, cx| {
                                        if *checked {
                                            m.changes.insert(key);
                                        } else {
                                            m.changes.remove(key);
                                        }
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(!batch, |d| d.child(label(key))),
                )
                .child(div().min_w_0().flex_1().child(control))
        };
        let button = |key: &'static str| {
            Button::new(key)
                .xsmall()
                .ghost()
                .label(label(key))
                .disabled(busy)
        };
        let mut rows = div()
            .id("server-fields")
            .test_support()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .gap_1()
            .pr_1();
        let form = &self.storage;
        let kind = value(&form.kind, cx);
        let storage = kind != "storage.ssh" && !batch && !defaults;
        let channels = SshChannels::current();
        if self.page == Page::Account {
            rows = rows
                .child(row(
                    "ssh.profile.name",
                    input("ssh.profile.name", &self.name),
                ))
                .child(row(
                    "server.description",
                    input("server.description", &self.description),
                ))
                .child(row(
                    "server.groups.title",
                    div()
                        .flex()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(input("server.groups.title", &self.group)),
                        )
                        .when(!store.data.groups.is_empty(), |d| {
                            d.child(self.group_picker(cx))
                        })
                        .into_any_element(),
                ))
                .child(row("storage.type", picker("storage.type", &form.kind)));
        }
        if self.page == Page::Account && storage {
            if kind == "storage.s3" {
                rows = rows
                    .child(self.s3_choices(busy, cx))
                    .child(row("s3.bucket", input("s3.bucket", &form.bucket)))
                    .child(row("storage.root", input("storage.root", &form.prefix)))
                    .child(row("s3.endpoint", input("s3.endpoint", &form.endpoint)))
                    .child(row("s3.region", input("s3.region", &form.region)))
                    .child(row(
                        "s3.credentials.auth",
                        picker("s3.credentials.auth", &form.auth),
                    ));
                match value(&form.auth, cx) {
                    "s3.credentials.profile" => {
                        rows = rows.child(row(
                            "s3.credentials.profile",
                            input("s3.credentials.profile", &form.profile),
                        ))
                    }
                    "s3.credentials.manual" => {
                        rows = rows
                            .child(row(
                                "s3.credentials.access",
                                input("s3.credentials.access", &form.access),
                            ))
                            .child(row(
                                "s3.credentials.secret",
                                input("s3.credentials.secret", &form.secret),
                            ))
                            .child(row(
                                "s3.credentials.token",
                                input("s3.credentials.token", &form.token),
                            ))
                    }
                    _ => {}
                }
                rows = rows
                    .child(
                        Checkbox::new("s3-path")
                            .label(label("s3.path"))
                            .checked(form.path_style)
                            .on_change(cx.listener(|m, v, _, cx| {
                                m.storage.path_style = *v;
                                m.storage.reset_test();
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("s3-ro")
                            .label(label("storage.ro"))
                            .checked(
                                form.read_only || value(&form.auth, cx) == "s3.credentials.public",
                            )
                            .disabled(value(&form.auth, cx) == "s3.credentials.public")
                            .on_change(cx.listener(|m, v, _, cx| {
                                m.storage.read_only = *v;
                                m.storage.reset_test();
                                cx.notify();
                            })),
                    );
                if !text(&form.endpoint, cx).is_empty() {
                    rows = rows.child(div().text_xs().child(label("s3.endpoint_warning")));
                }
            } else if matches!(kind, "storage.dav" | "storage.http" | "storage.ftp") {
                let url_key = if kind == "storage.ftp" {
                    "ftp.url"
                } else {
                    "web.url"
                };
                rows = rows
                    .child(row(url_key, input(url_key, &form.bucket)))
                    .child(row("ssh.user", input("ssh.user", &form.web_user)))
                    .child(row(
                        "ssh.password",
                        input("ssh.password", &form.web_password),
                    ))
                    .child(div().text_xs().child(label(if kind == "storage.ftp" {
                        "ftp.hint"
                    } else {
                        "web.hint"
                    })))
                    .when(kind == "storage.dav", |rows| {
                        rows.child(
                            Checkbox::new("web-ro")
                                .label(label("storage.ro"))
                                .checked(form.read_only)
                                .on_change(cx.listener(|m, v, _, cx| {
                                    m.storage.read_only = *v;
                                    m.storage.reset_test();
                                    cx.notify();
                                })),
                        )
                    });
            } else {
                rows = rows
                    .child(
                        button("rclone.remotes")
                            .disabled(busy || form.testing)
                            .on_click(cx.listener(|m, _, win, cx| m.pick_remote(win, cx))),
                    )
                    .child(row("rclone.remote", input("rclone.remote", &form.bucket)))
                    .child(row("storage.root", input("storage.root", &form.prefix)))
                    .child(div().text_xs().child(label("rclone.hint")));
            }
            rows = rows.child(
                button("storage.check")
                    .disabled(form.testing || busy)
                    .on_click(cx.listener(|m, _, _, cx| m.check_storage(cx))),
            );
            if let Some(result) = &form.result {
                rows = rows.child(div().text_xs().child(result.clone()));
            }
        } else if self.page == Page::Account || batch {
            rows = rows
                .child(row("ssh.host", input("ssh.host", &self.host)))
                .child(row("ssh.port", input("ssh.port", &self.port)))
                .child(row("ssh.user", input("ssh.user", &self.user)));
            let auth = value(&self.authentication, cx);
            let key_input = batch || matches!(auth, "ssh_password_key" | "ssh_only_key");
            let uses_key = auth == "ssh_only_key"
                || (auth == "ssh_password_key" && !self.key.read(cx).value().trim().is_empty());
            let hint = if batch {
                "ssh.hints.batch_key"
            } else {
                rows = rows.child(row("ssh.auth", picker("ssh.auth", &self.authentication)));
                match auth {
                    "ssh_agent" => "ssh.hints.agent",
                    "ssh_pageant" => "ssh.hints.pageant",
                    "ssh_interactive" => "ssh.hints.interactive",
                    "ssh_public_auto" => "ssh.hints.public_auto",
                    "ssh_prompts_auto" => "ssh.hints.prompts_auto",
                    "ssh_only_name" => "ssh.hints.name",
                    "ssh_only_password" => "ssh.hints.password",
                    _ if uses_key => "ssh.hints.key",
                    _ => "ssh.hints.autologin",
                }
            };
            rows = rows
                .child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label(hint)),
                )
                .child(row(
                    "ssh.keyfile",
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap_1()
                        .child(self.key_sources(busy, cx))
                        .when(key_input, |d| d.child(self.key_field(busy, cx)))
                        .into_any_element(),
                ));
            if !batch
                && matches!(
                    auth,
                    "ssh_password_key" | "ssh_only_key" | "ssh_only_password"
                )
            {
                let key = if uses_key {
                    "ssh.credentials.passphrase"
                } else {
                    "ssh.password"
                };
                rows = rows.child(row(
                    key,
                    Input::new(&self.password)
                        .id("password")
                        .aria_label(label(key))
                        .small()
                        .disabled(busy)
                        .into_any_element(),
                ));
            }
            if !batch {
                if let Some(session) = self.gateway(cx) {
                    let weak = Arc::downgrade(&session);
                    let checked = self
                        .jump
                        .as_ref()
                        .is_some_and(|s| std::sync::Weak::ptr_eq(s, &weak));
                    rows = rows.child(
                        Checkbox::new("ssh-gateway")
                            .label(format!("{} · {}", label("ssh.jump.via"), session.title))
                            .checked(checked)
                            .on_change(cx.listener(move |m, v: &bool, _, cx| {
                                m.jump = v.then(|| weak.clone());
                                cx.notify();
                            })),
                    );
                } else if self.jump.is_some() {
                    rows = rows.child(
                        Button::new("jump-clear")
                            .label(label("ssh.jump.gone"))
                            .on_click(cx.listener(|m, _, _, cx| {
                                m.jump = None;
                                cx.notify()
                            })),
                    );
                }
            }
        }
        if self.page == Page::Account && selected && self.access_fields(cx).is_some() {
            rows = rows.child(self.vault_bar(busy, cx));
        }
        if self.page != Page::Account {
            if !storage && channels.both() {
                rows = rows
                    .child(row(
                        "server.connection.double_click",
                        self.launch_picker(cx),
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("server.connection.double_click_hint")),
                    );
            }
            if batch {
                rows = rows
                    .child(row(
                        "server.groups.title",
                        input("server.groups.title", &self.group),
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("server.groups.hint")),
                    );
            }
            if storage || channels.files {
                rows = rows.child(row(
                    "server.layout.local",
                    input("server.layout.local", &self.local),
                ));
            }
            if !storage && channels.any() {
                rows = rows.child(row(
                    "server.layout.remote",
                    input("server.layout.remote", &self.remote),
                ));
            }
            if !storage && channels.terminal {
                rows = rows
                    .child(row(
                        "ssh.profile.scheme",
                        picker("ssh.profile.scheme", &self.scheme),
                    ))
                    .child(row(
                        "terminal.emulation",
                        picker("ssh.emulation", &self.emulation),
                    ))
                    .child(row(
                        "server.terminal.cols",
                        input("server.terminal.cols", &self.cols),
                    ))
                    .child(row(
                        "server.terminal.rows",
                        input("server.terminal.rows", &self.rows),
                    ))
                    .child(row(
                        "server.terminal.scrollback",
                        input("server.terminal.scrollback", &self.scrollback),
                    ))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("server.terminal.dimensions_hint")),
                    )
                    .child(self.appearance_rows(row, busy, cx))
                    .child(self.terminal_rows(row, busy, cx));
            }
            if !storage && channels.any() {
                rows = rows
                    .child(
                        div()
                            .pt_2()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("server.connection.network")),
                    )
                    .child(row(
                        "server.transport.timeout",
                        input("server.transport.timeout", &self.timeout),
                    ))
                    .child(row(
                        "server.transport.keepalive",
                        input("server.transport.keepalive", &self.keepalive),
                    ))
                    .child(self.transport_rows(row, busy, cx))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("server.connection.network_hint")),
                    )
                    .when(!defaults, |d| d.child(self.forward_editor(batch, busy, cx)));
            }
            rows = rows
                .when(storage || channels.files, |d| {
                    d.child(row(
                        "server.layout.view",
                        picker("server.layout.view", &self.view),
                    ))
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("server.edit.defaults_hint")),
                );
        }
        if !storage && channels.both() {
            rows = rows.child(row(
                "server.layout.mode",
                picker("server.layout.mode", &self.mode),
            ));
        } else if !storage
            && !batch
            && !defaults
            && let Some(mode) = channels.resolve(None)
        {
            rows = rows.child(row(
                "server.layout.mode",
                div().child(mode.list_label()).into_any_element(),
            ));
        }
        if !batch && !defaults {
            rows = rows.child(row(
                "server.layout.target",
                picker("server.layout.target", &self.target),
            ));
        }
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .when(!defaults && !batch, |d| {
                d.child(
                    Checkbox::new("server-favorite")
                        .label(label("server.catalog.favorite"))
                        .checked(self.favorite)
                        .on_change(cx.listener(|m, v, _, cx| {
                            m.favorite = *v;
                            cx.notify();
                        })),
                )
            })
            .when(selected && !defaults && !batch, |d| {
                d.child(
                    button("server.edit.copy").on_click(cx.listener(|m, _, win, cx| {
                        m.selected = None;
                        m.unlocked = None;
                        let name =
                            format!("{} {}", text(&m.name, cx), label("server.edit.copy_suffix"));
                        m.name.update(cx, |f, cx| {
                            f.set_value(name, win, cx);
                            f.select_all(win, cx);
                            f.focus(win, cx);
                        });
                        m.password.update(cx, |f, cx| f.set_value("", win, cx));
                        for field in [
                            &m.storage.secret,
                            &m.storage.access,
                            &m.storage.token,
                            &m.storage.web_password,
                        ] {
                            field.update(cx, |f, cx| f.set_value("", win, cx));
                        }
                        m.page = Page::Account;
                        cx.notify();
                    })),
                )
                .child(
                    Button::new("ssh-remove")
                        .ghost()
                        .xsmall()
                        .label(label("ssh.profile.remove"))
                        .disabled(busy)
                        .on_click(cx.listener(|m, _, win, cx| {
                            if let Some(id) = m.selected {
                                m.remove_profiles(Some(id), win, cx);
                            }
                        })),
                )
            })
            .child(div().flex_1())
            .child(
                Button::new("cancel")
                    .small()
                    .ghost()
                    .label(label("common.cancel"))
                    .on_click(cx.listener(|m, _, win, cx| m.close_form(win, cx))),
            )
            .when(!batch && !defaults, |d| {
                d.child(
                    Button::new("ok")
                        .small()
                        .label(label("ssh.login"))
                        .disabled(busy)
                        .tooltip(label("server.open.connect_unsaved"))
                        .on_click(cx.listener(|m, _, win, cx| m.connect_form(win, cx))),
                )
            })
            .child(
                Button::new("ssh-save")
                    .small()
                    .primary()
                    .label(label(if batch {
                        "server.preview"
                    } else if selected && !defaults {
                        "ssh.profile.update"
                    } else {
                        "ssh.profile.save"
                    }))
                    .disabled(busy || store.path.is_none() || batch && self.changes.is_empty())
                    .on_click(cx.listener(|m, _, win, cx| m.save(win, cx))),
            );
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .when(!batch && !defaults, |d| {
                d.child(
                    ButtonGroup::new("server-editor-pages")
                        .small()
                        .flex_shrink_0()
                        .children(
                            [
                                (Page::Account, "server.account"),
                                (Page::Options, "server.options"),
                            ]
                            .map(|(page, key)| {
                                Button::new(key)
                                    .label(label(key))
                                    .disabled(busy)
                                    .selected(self.page == page)
                                    .on_click(cx.listener(move |m, _, _, cx| {
                                        m.page = page;
                                        m.error = None;
                                        cx.notify();
                                    }))
                            }),
                        ),
                )
            })
            .when(batch, |d| d.child(label("server.edit.batch_hint")))
            .child(rows)
            .when(!batch && !defaults, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("ssh.profile.no_secrets")),
                )
            })
            .child(actions)
            .into_any_element()
    }
}

#[cfg(test)]
pub(super) fn apply_changes(
    p: &mut Profile,
    patch: &Profile,
    fields: &BTreeSet<&str>,
) -> Vec<String> {
    apply_named_changes(p, patch, fields, |_| None)
}

// Keep opaque vault references in saved profiles, never in the preview.
pub(super) fn apply_named_changes(
    p: &mut Profile,
    patch: &Profile,
    fields: &BTreeSet<&str>,
    key_name: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    if p.storage.is_some() {
        return Vec::new();
    }
    let mut changes = Vec::new();
    let mut update = |key: &'static str, before: String, after: String| {
        // Show dependent changes in the same preview that is committed.
        let reset = fields.contains("ssh.profile.scheme")
            && matches!(
                key,
                "settings.style.text" | "settings.style.background" | "server.colors.ansi"
            )
            || fields.contains("ssh.keyfile") && key == "ssh.auth";
        if (fields.contains(key) || reset) && before != after {
            let display = |value: String| {
                if key == "ssh.keyfile"
                    && let Some(fingerprint) = value.strip_prefix(itinavis_ssh::MANAGED_PREFIX)
                {
                    let name = key_name(&value).unwrap_or_else(|| label("keyring.title"));
                    return format!("{name} ({fingerprint})");
                }
                value
            };
            changes.push(format!(
                "{} · {} → {}",
                label(key),
                display(before),
                display(after)
            ));
            true
        } else {
            false
        }
    };
    if fields.contains("ssh.keyfile") {
        // A path is ineffective when an existing server forces another
        // authentication method. Include the method change in the preview.
        let next = if !patch.private_key.is_empty() {
            Some("ssh_only_key")
        } else {
            p.agent.as_deref().filter(|value| *value != "ssh_only_key")
        };
        if p.private_key != patch.private_key || p.agent.as_deref() != next {
            p.prefs.last_identity = None;
        }
        if update(
            "ssh.auth",
            option_label(p.agent.as_deref().unwrap_or("ssh_password_key")),
            option_label(next.unwrap_or("ssh_password_key")),
        ) {
            p.agent = next.map(str::to_owned);
        }
    }
    for (key, current, new) in [
        ("ssh.host", &mut p.host, &patch.host),
        ("ssh.user", &mut p.user, &patch.user),
        ("ssh.keyfile", &mut p.private_key, &patch.private_key),
        ("server.groups.title", &mut p.group, &patch.group),
    ] {
        if update(key, current.clone(), new.clone()) {
            current.clone_from(new);
            if matches!(key, "ssh.host" | "ssh.user") {
                p.prefs.last_identity = None;
            }
        }
    }
    if update("ssh.port", p.port.to_string(), patch.port.to_string()) {
        p.port = patch.port;
        p.prefs.last_identity = None;
    }
    appearance::apply_changes(&mut p.prefs, &patch.prefs, fields, &mut update);
    for (key, current, new) in [
        (
            "server.layout.local",
            &mut p.prefs.local_dir,
            &patch.prefs.local_dir,
        ),
        (
            "server.layout.remote",
            &mut p.prefs.remote_dir,
            &patch.prefs.remote_dir,
        ),
        (
            "ssh.profile.scheme",
            &mut p.prefs.terminal_scheme,
            &patch.prefs.terminal_scheme,
        ),
    ] {
        let display = |v: &Option<String>| {
            v.as_ref().map_or_else(
                || label("server.inherit"),
                |value| {
                    if key == "ssh.profile.scheme" {
                        option_label(value)
                    } else {
                        value.clone()
                    }
                },
            )
        };
        if update(key, display(current), display(new)) {
            current.clone_from(new);
        }
    }
    let mode = |m| {
        label(match m {
            Some(Mode::Files) => "server.layout.files",
            Some(Mode::Terminal) => "server.layout.terminal",
            Some(Mode::Both) => "server.layout.both",
            None => "server.inherit",
        })
    };
    if update(
        "server.layout.mode",
        mode(p.prefs.mode),
        mode(patch.prefs.mode),
    ) {
        p.prefs.mode = patch.prefs.mode;
    }
    if update(
        "server.connection.double_click",
        mode(p.prefs.double_click),
        mode(patch.prefs.double_click),
    ) {
        p.prefs.double_click = patch.prefs.double_click;
    }
    let term =
        |e: Option<Emulation>| e.map_or_else(|| label("server.inherit"), |e| e.term().to_owned());
    if update(
        "terminal.emulation",
        term(p.prefs.emulation),
        term(patch.prefs.emulation),
    ) {
        p.prefs.emulation = patch.prefs.emulation;
    }
    for (key, current, new) in [
        ("server.terminal.cols", &mut p.prefs.cols, patch.prefs.cols),
        (
            "server.transport.keepalive",
            &mut p.prefs.keepalive_secs,
            patch.prefs.keepalive_secs,
        ),
        (
            "server.transport.timeout",
            &mut p.prefs.connect_timeout_secs,
            patch.prefs.connect_timeout_secs,
        ),
        ("server.terminal.rows", &mut p.prefs.rows, patch.prefs.rows),
        (
            "server.terminal.scrollback",
            &mut p.prefs.scrollback,
            patch.prefs.scrollback,
        ),
    ] {
        let display = |n: Option<u32>| n.map_or_else(|| label("server.inherit"), |n| n.to_string());
        if update(key, display(*current), display(new)) {
            *current = new;
        }
    }
    if update(
        "server.connection.forwards",
        network::summary(&p.prefs.forwards),
        network::summary(&patch.prefs.forwards),
    ) {
        p.prefs.forwards.clone_from(&patch.prefs.forwards);
    }
    let view = |v| {
        label(match v {
            Some(FileView::Detail) => "server.layout.detail",
            Some(FileView::Brief) => "server.layout.brief",
            Some(FileView::Tree) => "navigation.mode.tree",
            Some(FileView::Columns) => "navigation.mode.columns",
            None => "server.inherit",
        })
    };
    if update(
        "server.layout.view",
        view(p.prefs.view),
        view(patch.prefs.view),
    ) {
        p.prefs.view = patch.prefs.view;
    }
    changes
}
