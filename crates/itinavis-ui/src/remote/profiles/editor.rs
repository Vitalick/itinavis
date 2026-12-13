use super::*;

fn optional(field: &Field, cx: &App) -> Option<String> {
    let path = text(field, cx);
    (!path.is_empty()).then_some(path)
}

impl Manager {
    pub(super) fn set_prefs(&self, p: &Preferences, win: &mut Window, cx: &mut Context<Self>) {
        for (f, s) in [(&self.local, &p.local_dir), (&self.remote, &p.remote_dir)] {
            f.update(cx, |f, cx| {
                f.set_value(s.clone().unwrap_or_default(), win, cx)
            });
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
            (&self.mode, mode),
            (&self.view, view),
        ] {
            field.update(cx, |f, cx| f.set_selected_value(&key, win, cx));
        }
    }

    fn prefs(&self, cx: &App) -> Preferences {
        let scheme = value(&self.scheme, cx);
        Preferences {
            local_dir: optional(&self.local, cx),
            remote_dir: optional(&self.remote, cx),
            terminal_scheme: (scheme != "server_inherit").then(|| scheme.to_owned()),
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
        }
    }

    pub(super) fn profile(&self, cx: &App) -> Profile {
        Profile {
            id: self
                .selected
                .unwrap_or_else(|| self.store.read(cx).data.new_id()),
            name: text(&self.name, cx),
            group: text(&self.group, cx),
            favorite: self.favorite,
            host: text(&self.host, cx),
            port: text(&self.port, cx).parse().unwrap_or(0),
            user: text(&self.user, cx),
            private_key: text(&self.key, cx),
            prefs: self.prefs(cx),
        }
    }

    fn save(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.store.read(cx).data.clone();
        let selection = match self.page {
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

    fn remove(&self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected else {
            return;
        };
        let store = self.store.read(cx);
        let Some(profile) = store.data.profile(id) else {
            return;
        };
        let mut description = format!(
            "{} · {}@{}:{}",
            profile.name, profile.user, profile.host, profile.port
        );
        if let Some(w) = self.owner.upgrade() {
            let count = w
                .read(cx)
                .files
                .values()
                .filter(|s| s.session.as_ref().is_some_and(|s| s.profile == Some(id)))
                .count();
            if count != 0 {
                description.push_str(&format!("\n{} · {count}", label("server_delete_live")));
            }
        }
        let owner = cx.weak_entity();
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            dialog
                .confirm()
                .title(label("server_delete"))
                .description(description.clone())
                .button_props(buttons("ssh_remove"))
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |m, cx| {
                        let mut next = m.store.read(cx).data.clone();
                        next.remove(id);
                        m.persist(next, None, win, cx);
                    });
                    true
                })
        });
    }

    fn preview(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let before = &self.store.read(cx).data;
        let mut next = before.clone();
        let patch = self.profile(cx);
        let mut lines = Vec::new();
        for p in &mut next.profiles {
            if self.checked.contains(&p.id) {
                let changes = apply_changes(p, &patch, &self.changes);
                if !changes.is_empty() {
                    lines.push(format!("{} · {}\n{}", p.name, p.host, changes.join("\n")));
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
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let next = next.clone();
            let previous = previous.clone();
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
                        .children(lines.iter().map(|line| div().py_1().child(line.clone()))),
                )
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |m, cx| {
                        if previous != m.store.read(cx).data {
                            m.error = Some("ssh_conflict");
                            cx.notify();
                            return;
                        }
                        m.checked.clear();
                        m.persist(next.clone(), m.selected, win, cx);
                    });
                    true
                })
        });
    }

    pub(super) fn editor(&self, cx: &Context<Self>) -> AnyElement {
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
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .gap_1()
            .pr_1();
        if self.page == Page::Account {
            rows = rows.child(row("ssh_name", input("ssh_name", &self.name)));
        }
        if self.page == Page::Account || batch {
            rows = rows
                .child(row("host", input("host", &self.host)))
                .child(row("port", input("port", &self.port)))
                .child(row("user", input("user", &self.user)));
            if !batch {
                rows = rows.child(row("password", input("password", &self.password)));
            }
            rows = rows.child(row("keyfile", input("keyfile", &self.key)));
        }
        if self.page != Page::Account {
            if !defaults {
                rows = rows
                    .child(row("server_group", input("server_group", &self.group)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("server_group_hint")),
                    );
            }
            rows = rows
                .child(row("server_local", input("server_local", &self.local)))
                .child(row("server_remote", input("server_remote", &self.remote)))
                .child(row("ssh_scheme", picker("ssh-scheme", &self.scheme)))
                .child(row("server_view", picker("server_view", &self.view)))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("server_defaults_hint")),
                );
        }
        rows = rows.child(row("server_mode", picker("server_mode", &self.mode)));
        if !batch && !defaults {
            rows = rows.child(row("server_target", picker("server_target", &self.target)));
        }
        let actions = div()
            .flex()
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
                    let name = format!("{} {}", text(&m.name, cx), label("server_copy_suffix"));
                    m.name.update(cx, |f, cx| {
                        f.set_value(name, win, cx);
                        f.select_all(win, cx);
                        f.focus(win, cx);
                    });
                    m.password.update(cx, |f, cx| f.set_value("", win, cx));
                    m.page = Page::Account;
                    cx.notify();
                })))
                .child(
                    Button::new("ssh-remove")
                        .ghost()
                        .xsmall()
                        .label(label("ssh_remove"))
                        .disabled(busy)
                        .on_click(cx.listener(|m, _, win, cx| m.remove(win, cx))),
                )
            })
            .child(div().flex_1())
            .child(
                Button::new("ssh-save")
                    .small()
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
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .child(
                div().flex().gap_1().flex_shrink_0().children(
                    [
                        (Page::Account, "server_account"),
                        (Page::Options, "server_options"),
                        (Page::Defaults, "server_defaults"),
                    ]
                    .map(|(page, key)| {
                        button(key).toggled(self.page == page).on_click(cx.listener(
                            move |m, _, win, cx| {
                                if matches!(m.page, Page::Batch | Page::Defaults) {
                                    m.choose(m.selected, win, cx);
                                }
                                if page == Page::Defaults {
                                    let prefs = m.store.read(cx).data.defaults.clone();
                                    m.set_prefs(&prefs, win, cx);
                                }
                                m.page = page;
                                m.error = None;
                                cx.notify();
                            },
                        ))
                    }),
                ),
            )
            .when(batch, |d| d.child(label("server_batch_hint")))
            .child(rows)
            .child(actions)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("ssh_no_secrets")),
            )
            .into_any_element()
    }
}

// One function produces both the preview and the exact records committed on confirmation.
pub(super) fn apply_changes(
    p: &mut Profile,
    patch: &Profile,
    fields: &BTreeSet<&str>,
) -> Vec<String> {
    let mut changes = Vec::new();
    let mut update = |key: &'static str, before: String, after: String| {
        if fields.contains(key) && before != after {
            changes.push(format!("{} · {} → {}", label(key), before, after));
            true
        } else {
            false
        }
    };
    for (key, current, new) in [
        ("host", &mut p.host, &patch.host),
        ("user", &mut p.user, &patch.user),
        ("keyfile", &mut p.private_key, &patch.private_key),
        ("server_group", &mut p.group, &patch.group),
    ] {
        if update(key, current.clone(), new.clone()) {
            current.clone_from(new);
        }
    }
    if update("port", p.port.to_string(), patch.port.to_string()) {
        p.port = patch.port;
    }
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
