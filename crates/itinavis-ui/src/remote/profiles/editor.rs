use super::*;
use gpui_kit::component::button::ButtonGroup;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};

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
        for (f, s) in [(&self.local, &p.local_dir), (&self.remote, &p.remote_dir)] {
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
            Some(Mode::Files) => "server_files",
            Some(Mode::Terminal) => "server_terminal",
            Some(Mode::Both) => "server_both",
            None => "server_inherit",
        };
        let view = match p.view {
            Some(FileView::Detail) => "server_detail",
            Some(FileView::Brief) => "server_brief",
            Some(FileView::Tree) => "nav_tree",
            Some(FileView::Columns) => "nav_columns",
            None => "server_inherit",
        };
        let scheme = p.scheme().map_or("server_inherit", Scheme::key);
        for (field, key) in [
            (&self.scheme, scheme),
            (
                &self.emulation,
                p.emulation.map_or("server_inherit", Emulation::term),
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
                "server_files" => Some(Mode::Files),
                "server_terminal" => Some(Mode::Terminal),
                "server_both" => Some(Mode::Both),
                _ => None,
            },
            view: match value(&self.view, cx) {
                "server_detail" => Some(FileView::Detail),
                "server_brief" => Some(FileView::Brief),
                "nav_tree" => Some(FileView::Tree),
                "nav_columns" => Some(FileView::Columns),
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
            self.changes.insert("keyfile");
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
                .map_or_else(|| label("keyring_title"), |(_, name)| name.clone());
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
                        .label(label("keyring_detach"))
                        .tooltip(label("keyring_detach_hint"))
                        .disabled(busy)
                        .on_click(cx.listener(|m, _, win, cx| m.use_key(String::new(), win, cx))),
                )
                .into_any_element();
        }
        Input::new(&self.key)
            .id("keyfile")
            .aria_label(label("keyfile"))
            .small()
            .cleanable(true)
            .disabled(busy)
            .into_any_element()
    }

    fn key_sources(&self, busy: bool, cx: &Context<Self>) -> ButtonGroup {
        ButtonGroup::new("ssh-key-sources")
            .small()
            .outline()
            .disabled(busy)
            .child(
                Button::new("pick-key-file")
                    .label(label("ssh_pick_key"))
                    .on_click(cx.listener(|m, _, win, cx| m.pick_key(win, cx))),
            )
            .child(
                Button::new("pick-managed-key")
                    .label(label("keyring_title"))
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
                if matches!(&profile.storage,Some(Storage::S3{settings,..}) if value(&self.storage.auth,cx)=="s3_profile" && settings.profile.is_empty())
                {
                    self.error = Some("s3_keys_needed");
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
            if self.store.read(cx).checked.contains(&p.id) && !p.unavailable() {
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
            self.error = Some("server_no_changes");
            cx.notify();
            return;
        }
        if self.changes.contains("server_group")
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
                .title(label("server_preview"))
                .button_props(buttons("apply"))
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
                        if store.busy || previous != store.data || checked != store.checked {
                            m.error = Some("ssh_conflict");
                            cx.notify();
                            return;
                        }
                        m.commit_catalog(
                            next.clone(),
                            m.selected,
                            CatalogChange::Batch(checked.clone()),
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
            .label(label("server_choose_group"))
            .dropdown_caret(true)
            .disabled(self.store.read(cx).busy)
            .dropdown_menu(move |mut menu, _, cx| {
                let mut groups = store.read(cx).data.groups.clone();
                groups.sort_by_cached_key(|g| g.to_lowercase());
                let selected = text(&field, cx);
                for name in std::iter::once(String::new()).chain(groups) {
                    let field = field.clone();
                    let caption = if name.is_empty() {
                        label("server_ungrouped")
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
                        .label(label("cancel"))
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
            Select::new(field)
                .id(key)
                .small()
                .accessibility_label(label(key))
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
        let storage = kind != "storage_ssh" && !batch && !defaults;
        let channels = SshChannels::current();
        if self.page == Page::Account {
            rows = rows
                .child(row("ssh_name", input("ssh_name", &self.name)))
                .child(row(
                    "server_group",
                    div()
                        .flex()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(input("server_group", &self.group)),
                        )
                        .when(!store.data.groups.is_empty(), |d| {
                            d.child(self.group_picker(cx))
                        })
                        .into_any_element(),
                ))
                .child(row("storage_type", picker("storage_type", &form.kind)));
        }
        if self.page == Page::Account && storage {
            if kind == "storage_s3" {
                rows = rows
                    .child(self.s3_choices(busy, cx))
                    .child(row("s3_bucket", input("s3_bucket", &form.bucket)))
                    .child(row("storage_root", input("storage_root", &form.prefix)))
                    .child(row("s3_endpoint", input("s3_endpoint", &form.endpoint)))
                    .child(row("s3_region", input("s3_region", &form.region)))
                    .child(row("s3_auth", picker("s3_auth", &form.auth)));
                match value(&form.auth, cx) {
                    "s3_profile" => {
                        rows = rows.child(row("s3_profile", input("s3_profile", &form.profile)))
                    }
                    "s3_manual" => {
                        rows = rows
                            .child(row("s3_access", input("s3_access", &form.access)))
                            .child(row("s3_secret", input("s3_secret", &form.secret)))
                            .child(row("s3_token", input("s3_token", &form.token)))
                    }
                    _ => {}
                }
                rows = rows
                    .child(
                        Checkbox::new("s3-path")
                            .label(label("s3_path"))
                            .checked(form.path_style)
                            .on_change(cx.listener(|m, v, _, cx| {
                                m.storage.path_style = *v;
                                m.storage.reset_test();
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("s3-ro")
                            .label(label("storage_ro"))
                            .checked(form.read_only || value(&form.auth, cx) == "s3_public")
                            .disabled(value(&form.auth, cx) == "s3_public")
                            .on_change(cx.listener(|m, v, _, cx| {
                                m.storage.read_only = *v;
                                m.storage.reset_test();
                                cx.notify();
                            })),
                    );
                if !text(&form.endpoint, cx).is_empty() {
                    rows = rows.child(div().text_xs().child(label("s3_endpoint_warning")));
                }
            } else if matches!(kind, "storage_dav" | "storage_http" | "storage_ftp") {
                let url_key = if kind == "storage_ftp" {
                    "ftp_url"
                } else {
                    "web_url"
                };
                rows = rows
                    .child(row(url_key, input(url_key, &form.bucket)))
                    .child(row("user", input("user", &form.web_user)))
                    .child(row("password", input("password", &form.web_password)))
                    .child(div().text_xs().child(label(if kind == "storage_ftp" {
                        "ftp_hint"
                    } else {
                        "web_hint"
                    })))
                    .when(kind == "storage_dav", |rows| {
                        rows.child(
                            Checkbox::new("web-ro")
                                .label(label("storage_ro"))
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
                        button("rclone_remotes")
                            .disabled(busy || form.testing)
                            .on_click(cx.listener(|m, _, win, cx| m.pick_remote(win, cx))),
                    )
                    .child(row("rclone_remote", input("rclone_remote", &form.bucket)))
                    .child(row("storage_root", input("storage_root", &form.prefix)))
                    .child(div().text_xs().child(label("rclone_hint")));
            }
            rows = rows.child(
                button("storage_check")
                    .disabled(form.testing || busy)
                    .on_click(cx.listener(|m, _, _, cx| m.check_storage(cx))),
            );
            if let Some(result) = &form.result {
                rows = rows.child(div().text_xs().child(result.clone()));
            }
        } else if self.page == Page::Account || batch {
            rows = rows
                .child(row("host", input("host", &self.host)))
                .child(row("port", input("port", &self.port)))
                .child(row("user", input("user", &self.user)));
            let auth = value(&self.authentication, cx);
            let key_input = batch || matches!(auth, "ssh_password_key" | "ssh_only_key");
            let uses_key = auth == "ssh_only_key"
                || (auth == "ssh_password_key" && !self.key.read(cx).value().trim().is_empty());
            let hint = if batch {
                "ssh_batch_key_hint"
            } else {
                rows = rows.child(row("ssh_auth", picker("ssh_auth", &self.authentication)));
                match auth {
                    "ssh_agent" => "ssh_agent_hint",
                    "ssh_pageant" => "ssh_pageant_hint",
                    "ssh_interactive" => "ssh_interactive_hint",
                    "ssh_public_auto" => "ssh_public_auto_hint",
                    "ssh_prompts_auto" => "ssh_prompts_auto_hint",
                    "ssh_only_name" => "ssh_name_hint",
                    "ssh_only_password" => "ssh_password_hint",
                    _ if uses_key => "ssh_key_hint",
                    _ => "ssh_autologin_hint",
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
                    "keyfile",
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
                    "ssh_passphrase"
                } else {
                    "password"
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
                            .label(format!("{} · {}", label("jump_via"), session.title))
                            .checked(checked)
                            .on_change(cx.listener(move |m, v: &bool, _, cx| {
                                m.jump = v.then(|| weak.clone());
                                cx.notify();
                            })),
                    );
                } else if self.jump.is_some() {
                    rows = rows.child(
                        Button::new("jump-clear")
                            .label(label("jump_gone"))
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
                    .child(row("server_double_click", self.launch_picker(cx)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("server_double_click_hint")),
                    );
            }
            if batch {
                rows = rows
                    .child(row("server_group", input("server_group", &self.group)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("server_group_hint")),
                    );
            }
            if storage || channels.files {
                rows = rows.child(row("server_local", input("server_local", &self.local)));
            }
            if !storage && channels.any() {
                rows = rows.child(row("server_remote", input("server_remote", &self.remote)));
            }
            if !storage && channels.terminal {
                rows = rows
                    .child(row("ssh_scheme", picker("ssh-scheme", &self.scheme)))
                    .child(row(
                        "terminal_emulation",
                        picker("ssh-emulation", &self.emulation),
                    ))
                    .child(row("server_cols", input("server_cols", &self.cols)))
                    .child(row("server_rows", input("server_rows", &self.rows)))
                    .child(row(
                        "server_scrollback",
                        input("server_scrollback", &self.scrollback),
                    ))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("server_dimensions_hint")),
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
                            .child(label("server_network")),
                    )
                    .child(row(
                        "server_timeout",
                        input("server_timeout", &self.timeout),
                    ))
                    .child(row(
                        "server_keepalive",
                        input("server_keepalive", &self.keepalive),
                    ))
                    .child(self.transport_rows(row, busy, cx))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("server_network_hint")),
                    )
                    .when(!defaults, |d| d.child(self.forward_editor(batch, busy, cx)));
            }
            rows = rows
                .when(storage || channels.files, |d| {
                    d.child(row("server_view", picker("server_view", &self.view)))
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("server_defaults_hint")),
                );
        }
        if !storage && channels.both() {
            rows = rows.child(row("server_mode", picker("server_mode", &self.mode)));
        } else if !storage
            && !batch
            && !defaults
            && let Some(mode) = channels.resolve(None)
        {
            rows = rows.child(row(
                "server_mode",
                div().child(mode.list_label()).into_any_element(),
            ));
        }
        if !batch && !defaults {
            rows = rows.child(row("server_target", picker("server_target", &self.target)));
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
                        .label(label("server_favorite"))
                        .checked(self.favorite)
                        .on_change(cx.listener(|m, v, _, cx| {
                            m.favorite = *v;
                            cx.notify();
                        })),
                )
            })
            .when(selected && !defaults && !batch, |d| {
                d.child(button("server_copy").on_click(cx.listener(|m, _, win, cx| {
                    m.selected = None;
                    m.unlocked = None;
                    let name = format!("{} {}", text(&m.name, cx), label("server_copy_suffix"));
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
                })))
                .child(
                    Button::new("ssh-remove")
                        .ghost()
                        .xsmall()
                        .label(label("ssh_remove"))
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
                    .label(label("cancel"))
                    .on_click(cx.listener(|m, _, win, cx| m.close_form(win, cx))),
            )
            .when(!batch && !defaults, |d| {
                d.child(
                    Button::new("ok")
                        .small()
                        .label(label("login"))
                        .disabled(busy)
                        .tooltip(label("server_connect_unsaved"))
                        .on_click(cx.listener(|m, _, win, cx| m.connect_form(win, cx))),
                )
            })
            .child(
                Button::new("ssh-save")
                    .small()
                    .primary()
                    .label(label(if batch {
                        "server_preview"
                    } else if selected && !defaults {
                        "ssh_update"
                    } else {
                        "ssh_save"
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
                                (Page::Account, "server_account"),
                                (Page::Options, "server_options"),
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
            .when(batch, |d| d.child(label("server_batch_hint")))
            .child(rows)
            .when(!batch && !defaults, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("ssh_no_secrets")),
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
        let reset = fields.contains("ssh_scheme")
            && matches!(key, "base_text" | "base_bg" | "server_ansi")
            || fields.contains("keyfile") && key == "ssh_auth";
        if (fields.contains(key) || reset) && before != after {
            let display = |value: String| {
                if key == "keyfile"
                    && let Some(fingerprint) = value.strip_prefix(itinavis_ssh::MANAGED_PREFIX)
                {
                    let name = key_name(&value).unwrap_or_else(|| label("keyring_title"));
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
    if fields.contains("keyfile") {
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
            "ssh_auth",
            label(p.agent.as_deref().unwrap_or("ssh_password_key")),
            label(next.unwrap_or("ssh_password_key")),
        ) {
            p.agent = next.map(str::to_owned);
        }
    }
    for (key, current, new) in [
        ("host", &mut p.host, &patch.host),
        ("user", &mut p.user, &patch.user),
        ("keyfile", &mut p.private_key, &patch.private_key),
        ("server_group", &mut p.group, &patch.group),
    ] {
        if update(key, current.clone(), new.clone()) {
            current.clone_from(new);
            if matches!(key, "host" | "user") {
                p.prefs.last_identity = None;
            }
        }
    }
    if update("port", p.port.to_string(), patch.port.to_string()) {
        p.port = patch.port;
        p.prefs.last_identity = None;
    }
    appearance::apply_changes(&mut p.prefs, &patch.prefs, fields, &mut update);
    for (key, current, new) in [
        (
            "server_local",
            &mut p.prefs.local_dir,
            &patch.prefs.local_dir,
        ),
        (
            "server_remote",
            &mut p.prefs.remote_dir,
            &patch.prefs.remote_dir,
        ),
        (
            "ssh_scheme",
            &mut p.prefs.terminal_scheme,
            &patch.prefs.terminal_scheme,
        ),
    ] {
        let display = |v: &Option<String>| {
            v.as_ref().map_or_else(
                || label("server_inherit"),
                |value| {
                    if key == "ssh_scheme" {
                        label(value)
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
            Some(Mode::Files) => "server_files",
            Some(Mode::Terminal) => "server_terminal",
            Some(Mode::Both) => "server_both",
            None => "server_inherit",
        })
    };
    if update("server_mode", mode(p.prefs.mode), mode(patch.prefs.mode)) {
        p.prefs.mode = patch.prefs.mode;
    }
    if update(
        "server_double_click",
        mode(p.prefs.double_click),
        mode(patch.prefs.double_click),
    ) {
        p.prefs.double_click = patch.prefs.double_click;
    }
    let term =
        |e: Option<Emulation>| e.map_or_else(|| label("server_inherit"), |e| e.term().to_owned());
    if update(
        "terminal_emulation",
        term(p.prefs.emulation),
        term(patch.prefs.emulation),
    ) {
        p.prefs.emulation = patch.prefs.emulation;
    }
    for (key, current, new) in [
        ("server_cols", &mut p.prefs.cols, patch.prefs.cols),
        (
            "server_keepalive",
            &mut p.prefs.keepalive_secs,
            patch.prefs.keepalive_secs,
        ),
        (
            "server_timeout",
            &mut p.prefs.connect_timeout_secs,
            patch.prefs.connect_timeout_secs,
        ),
        ("server_rows", &mut p.prefs.rows, patch.prefs.rows),
        (
            "server_scrollback",
            &mut p.prefs.scrollback,
            patch.prefs.scrollback,
        ),
    ] {
        let display = |n: Option<u32>| n.map_or_else(|| label("server_inherit"), |n| n.to_string());
        if update(key, display(*current), display(new)) {
            *current = new;
        }
    }
    if update(
        "server_forwards",
        network::summary(&p.prefs.forwards),
        network::summary(&patch.prefs.forwards),
    ) {
        p.prefs.forwards.clone_from(&patch.prefs.forwards);
    }
    let view = |v| {
        label(match v {
            Some(FileView::Detail) => "server_detail",
            Some(FileView::Brief) => "server_brief",
            Some(FileView::Tree) => "nav_tree",
            Some(FileView::Columns) => "nav_columns",
            None => "server_inherit",
        })
    };
    if update("server_view", view(p.prefs.view), view(patch.prefs.view)) {
        p.prefs.view = patch.prefs.view;
    }
    changes
}
