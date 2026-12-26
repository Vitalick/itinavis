use super::super::option_label;
use super::*;
use gpui_kit::{Div, InteractiveElement, StatefulInteractiveElement};

#[derive(Default)]
pub(super) struct Summary<'a> {
    pub ready: usize,
    pub attention: usize,
    pub unknown: usize,
    pub selected: BTreeMap<&'static str, usize>,
    pub omitted: std::collections::BTreeMap<&'static str, usize>,
    pub fields: std::collections::BTreeMap<&'a str, usize>,
}

impl Plan {
    pub(super) fn summary(&self) -> Summary<'_> {
        let mut summary = Summary::default();
        for row in self.rows.iter().filter(|r| r.checked) {
            if !row.has_issue() {
                summary.ready += 1;
            } else {
                summary.attention += 1;
            }
            for part in row
                .fields()
                .filter(|part| !row.report.omitted.contains(part))
            {
                *summary.selected.entry(part.key()).or_default() += 1;
            }
            for part in &row.report.omitted {
                *summary.omitted.entry(part.key()).or_default() += 1;
            }
            summary.unknown += row.report.unknown;
            for name in &row.report.review {
                *summary.fields.entry(name).or_default() += 1;
            }
        }
        summary
    }
}

impl LegacyImportPreview {
    pub(super) fn overview(&self, win: &mut Window, cx: &mut Context<Self>) {
        let Summary {
            ready,
            attention,
            unknown,
            selected,
            omitted,
            fields,
        } = self.plan.summary();
        let has_sessions = !self.plan.rows.is_empty();
        let status = has_sessions.then(|| {
            format!(
                "{} {}/{} · {} {} · {} {}",
                label("legacy.xml.servers"),
                ready + attention,
                self.plan.rows.len(),
                label("legacy.review.ready"),
                ready,
                label("legacy.review.attention"),
                attention
            )
        });
        let skipped = self.plan.plugin_notice();
        let issues = self
            .plan
            .rows
            .iter()
            .filter_map(Choice::named_issue)
            .collect::<Vec<_>>();
        let servers = self
            .plan
            .rows
            .iter()
            .filter(|r| r.checked)
            .map(|r| r.title.clone())
            .collect::<Vec<_>>();
        let commands = self
            .plan
            .commands
            .iter()
            .filter(|command| command.checked)
            .map(CommandChoice::path)
            .collect::<Vec<_>>();
        let commands_total = self.plan.commands.len();
        let command_issues = self
            .plan
            .commands
            .iter()
            .filter_map(|command| {
                command
                    .reason
                    .map(|key| format!("{} - {}", command.path(), label(key)))
            })
            .collect::<Vec<_>>();
        let commands_skipped = self.plan.skipped_commands;
        let selected_fields = selected.values().sum::<usize>();
        let total_fields = selected_fields + omitted.values().sum::<usize>();
        let selected = selected
            .into_iter()
            .map(|(key, n)| format!("{} ({n})", label(key)))
            .collect::<Vec<_>>()
            .join(", ");
        let can_edit = self.plan.rows.iter().any(|r| r.profile.is_some());
        let mut excluded = self.plan.excluded.join(", ");
        if self.plan.unknown_sections > 0 {
            excluded.push_str(&format!(" (+{})", self.plan.unknown_sections));
        }
        let mut fields = fields
            .into_iter()
            .map(|(name, n)| (name.to_owned(), n))
            .collect::<Vec<_>>();
        if unknown > 0 {
            fields.push((label("legacy.review.unknown_names"), unknown));
        }
        fields.sort_by_key(|(_, n)| *n);
        let omitted = omitted
            .into_iter()
            .map(|(key, n)| format!("{} ({n})", label(key)))
            .collect::<Vec<_>>()
            .join(", ");
        let owner = cx.weak_entity();
        win.open_dialog(cx, move |d, win, cx| {
            let edit = owner.clone();
            crate::controls::import_dialog_layout(d, 0.06, win, cx)
                .title(label("legacy.review.overview"))
                .width(px(820.).min(win.viewport_size().width * 0.94))
                .when_some(status.clone(), |d, status| d.child(status))
                .when_some(skipped.clone(), |d, notice| {
                    d.child(div().text_sm().child(notice))
                })
                .when(has_sessions, |d| {
                    d.child(
                        div()
                            .flex()
                            .gap_1()
                            .items_center()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .text_sm()
                                    .child(label("legacy.manual")),
                            )
                            .child(
                                Button::new("legacy-summary-fields")
                                    .small()
                                    .label(label("legacy.fields.title"))
                                    .disabled(!can_edit)
                                    .on_click(move |_, win, cx| {
                                        win.close_dialog(cx);
                                        let _ = edit.update(cx, |v, cx| v.options(None, win, cx));
                                    }),
                            ),
                    )
                })
                .when(!excluded.is_empty(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .child(format!("{} · {excluded}", label("legacy.review.global"))),
                    )
                })
                .child(
                    div()
                        .id("legacy-unmapped")
                        .max_h(
                            (win.viewport_size().height * 0.88 - win.rem_size() * 18.).max(px(96.)),
                        )
                        .overflow_y_scroll()
                        .text_xs()
                        .when(has_sessions, |d| {
                            d.child(div().text_sm().child(format!(
                                "{} {selected_fields}/{total_fields}",
                                label("legacy.xml.settings")
                            )))
                            .child(selected.clone())
                            .when(!omitted.is_empty(), |d| {
                                d.child(div().child(format!(
                                    "{} · {omitted}",
                                    label("legacy.fields.omitted")
                                )))
                            })
                        })
                        .when(commands_total > 0, |d| {
                            d.child(div().text_sm().child(format!(
                                "{} {}/{commands_total}",
                                label("legacy.xml.commands"),
                                commands.len()
                            )))
                            .children(commands.iter().cloned().map(|name| div().child(name)))
                            .children(
                                command_issues.iter().cloned().map(|issue| {
                                    div().text_color(cx.theme().muted_foreground).child(issue)
                                }),
                            )
                        })
                        .when(commands_skipped > 0, |d| {
                            d.child(format!("{} {commands_skipped}", label("legacy.commands")))
                        })
                        .when(!servers.is_empty(), |d| {
                            d.child(div().text_sm().child(label("legacy.xml.servers")))
                                .children(servers.iter().cloned().map(|name| div().child(name)))
                        })
                        .when(!issues.is_empty(), |d| {
                            d.child(div().text_sm().child(label("legacy.review.servers")))
                                .children(issues.iter().map(|issue| {
                                    div().text_color(cx.theme().danger).child(issue.clone())
                                }))
                        })
                        .when(!fields.is_empty(), |d| {
                            d.child(div().text_sm().child(label("legacy.review.unmapped")))
                        })
                        .children(fields.iter().map(|(name, count)| {
                            div()
                                .flex()
                                .justify_between()
                                .child(name.clone())
                                .child(count.to_string())
                        })),
                )
        });
    }

    pub(super) fn set_source(&mut self, one: Option<usize>, value: &str) {
        for (index, row) in self.plan.rows.iter_mut().enumerate() {
            if one.map_or(!row.checked || !row.in_scope(self.issues_only), |i| {
                i != index
            }) {
                continue;
            }
            let Some(profile) = row.profile.as_mut().filter(|p| p.storage.is_none()) else {
                continue;
            };
            profile.private_key.clear();
            profile.agent = match value {
                "" => row.report.original_auth.clone(),
                "ssh_agent" | "ssh_pageant" | "ssh_only_password" | "ssh_interactive"
                | "ssh_public_auto" | "ssh_prompts_auto" | "ssh_only_name" => {
                    Some(value.to_owned())
                }
                _ => {
                    profile.private_key = value.to_owned();
                    Some("ssh_only_key".into())
                }
            };
            row.reason = row.report.issue(profile);
        }
    }

    fn source_button(
        &self,
        one: Option<usize>,
        title: String,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut sources = vec![
            (label("legacy.auth_original"), String::new()),
            (label("ssh.authentication.agent"), "ssh_agent".to_string()),
        ];
        for method in [
            "ssh_public_auto",
            "ssh_prompts_auto",
            "ssh_interactive",
            "ssh_only_password",
            "ssh_only_name",
        ] {
            sources.push((option_label(method), method.to_owned()));
        }
        if itinavis_ssh::Agent::Pageant.is_supported() {
            sources.push((
                label("ssh.authentication.pageant"),
                "ssh_pageant".to_string(),
            ));
        }
        sources.extend(
            self.identities
                .iter()
                .map(|(name, id)| (format!("{} · {name}", label("keyring.title")), id.clone())),
        );
        let owner = cx.weak_entity();
        Button::new(("import-source", one.unwrap_or(4096)))
            .small()
            .label(title)
            .disabled(
                one.is_none()
                    && !self.plan.rows.iter().any(|r| {
                        r.checked
                            && r.in_scope(self.issues_only)
                            && r.profile.as_ref().is_some_and(|p| p.storage.is_none())
                    }),
            )
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (name, key) in &sources {
                    let owner = owner.clone();
                    let key = key.clone();
                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                        move |_, win, cx| {
                            let _ = owner.update(cx, |v, cx| {
                                v.set_source(one, &key);
                                cx.notify();
                            });
                            if one.is_some() {
                                win.close_dialog(cx);
                            }
                        },
                    ));
                }
                menu
            })
    }

    pub(super) fn source_bar(&self, cx: &Context<Self>) -> Div {
        let mut selected = self
            .plan
            .rows
            .iter()
            .filter(|r| r.checked && r.in_scope(self.issues_only))
            .filter_map(|row| {
                let profile = row.profile.as_ref().filter(|p| p.storage.is_none())?;
                Some(
                    if profile.agent == row.report.original_auth && profile.private_key.is_empty() {
                        label("legacy.auth_original")
                    } else {
                        self.source_name(profile)
                    },
                )
            });
        let mut source = selected
            .next()
            .unwrap_or_else(|| label("legacy.auth_original"));
        if selected.any(|s| s != source) {
            source = label("legacy.review.mixed");
        }
        div()
            .flex()
            .gap_2()
            .items_center()
            .text_xs()
            .child(label(if self.issues_only {
                "legacy.sources_filtered"
            } else {
                "legacy.sources"
            }))
            .child(self.source_button(None, source, cx))
    }

    fn source_name(&self, p: &Profile) -> String {
        self.identities
            .iter()
            .find(|(_, id)| id == &p.private_key)
            .map(|(name, _)| format!("{} · {name}", label("keyring.title")))
            .unwrap_or_else(|| option_label(p.agent.as_deref().unwrap_or("ssh_password_key")))
    }

    pub(super) fn review(&self, i: usize, win: &mut Window, cx: &mut Context<Self>) {
        let row = &self.plan.rows[i];
        let report = &row.report;
        let mut applied = vec![];
        if let Some(reason) = row.issue_label() {
            applied.push(reason);
        }
        let mut source = None;
        if let Some(profile) = &row.effective() {
            let prefs = &profile.prefs;
            if profile.storage.is_none() {
                source = Some(if report.needs_method && profile.agent.is_none() {
                    label("legacy.xml.choose_method")
                } else {
                    self.source_name(profile)
                });
                applied.push(format!(
                    "{} · {}{}",
                    label("ssh.user"),
                    if profile.user.is_empty() {
                        format!(
                            "{} · {}",
                            label("legacy.os_login"),
                            profile.effective_user()
                        )
                    } else {
                        profile.user.clone()
                    },
                    if report.inherited && !profile.user.is_empty() {
                        format!(" ({})", label("legacy.review.inherited"))
                    } else {
                        String::new()
                    }
                ));
                let mut terminal = vec![];
                if let Some(name) = report.design_name()
                    && (prefs.foreground.is_some()
                        || prefs.terminal_scheme.is_some()
                        || (report.profile_font
                            && (prefs.font_family.is_some()
                                || prefs.font_size.is_some()
                                || prefs.face.is_some()
                                || prefs.ansi_colors.is_some())))
                {
                    terminal.push(name.clone());
                }
                if let Some(term) = prefs.emulation {
                    terminal.push(term.term().to_string());
                }
                if let Some(colors) = prefs.scheme() {
                    terminal.push(label(crate::terminal::scheme_label(colors)));
                }
                if prefs.cols.is_some() || prefs.rows.is_some() {
                    let axis =
                        |n: Option<u32>| n.map_or_else(|| "·".to_string(), |n| n.to_string());
                    terminal.push(format!("{}×{}", axis(prefs.cols), axis(prefs.rows)));
                }
                if let Some(lines) = prefs.scrollback {
                    terminal.push(format!("{} {lines}", label("server.terminal.scrollback")));
                }
                if let Some(font) = &prefs.font_family {
                    terminal.push(font.clone());
                }
                if let Some(size) = prefs.font_size {
                    terminal.push(format!("{size} px"));
                }
                use super::super::appearance::extras::{face_text, keymap_text};
                if prefs.face.is_some() {
                    terminal.push(face_text(prefs.face));
                }
                if let Some(keys) = &prefs.keymap {
                    terminal.push(format!(
                        "{} · {}",
                        label("server.terminal.keymap"),
                        keymap_text(Some(keys))
                    ));
                }
                if let Some(mode) = prefs.logging {
                    terminal.push(format!(
                        "{} · {}",
                        label("server.terminal.logging"),
                        label(mode.label())
                    ));
                }
                if let Some(retries) = prefs.keepalive_max {
                    terminal.push(format!(
                        "{} {retries}",
                        label("server.transport.keepalive_max")
                    ));
                }
                if let Some(family) = prefs.address_family {
                    terminal.push(if family == 0 {
                        label("server.transport.ip_auto")
                    } else {
                        format!("IPv{family}")
                    });
                }
                for (key, enabled) in [
                    ("server.transport.nodelay", prefs.nodelay),
                    ("server.transport.compression", prefs.compression),
                ] {
                    if let Some(value) = enabled {
                        terminal.push(format!(
                            "{} · {}",
                            label(key),
                            label(if value {
                                "server.transport.option_on"
                            } else {
                                "server.transport.option_off"
                            })
                        ));
                    }
                }
                for (key, value) in [
                    ("settings.style.text", prefs.foreground),
                    ("settings.style.background", prefs.background),
                ] {
                    if let Some(rgb) = value {
                        terminal.push(format!("{} #{rgb:06X}", label(key)));
                    }
                }
                if prefs.ansi_colors.is_some() {
                    terminal.push(label("legacy.fields.ansi"));
                }
                if let Some(n) = prefs.keepalive_secs {
                    terminal.push(format!("{} {n}", label("server.transport.keepalive")));
                }
                if let Some(n) = prefs.connect_timeout_secs {
                    terminal.push(format!("{} {n}", label("server.transport.timeout")));
                }
                if !prefs.forwards.is_empty() {
                    applied.push(super::super::network::summary(&prefs.forwards));
                    applied.push(label("legacy.fields.forwards_hint"));
                }
                if !terminal.is_empty() {
                    applied.push(terminal.join(" · "));
                }
            }
            for path in [&prefs.local_dir, &prefs.remote_dir].into_iter().flatten() {
                applied.push(path.clone());
            }
        }
        if !report.omitted.is_empty() {
            applied.push(format!(
                "{} · {}",
                label("legacy.fields.omitted"),
                report
                    .omitted
                    .iter()
                    .map(|p| label(p.key()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let editable = row.profile.is_some();
        let warnings = report.review.iter().cloned().collect::<Vec<_>>().join(", ");
        let count = report.review.len() + report.unknown;
        let title = row.title.clone();
        let destination = self.destination(Entry::Server(i), win, cx);
        let owner = cx.weak_entity();
        win.open_dialog(cx, move |d, win, cx| {
            let edit = owner.clone();
            let mut d = crate::controls::import_dialog_layout(d, 0.05, win, cx)
                .title(label("legacy.review.title"))
                .width(px(730.).min(win.viewport_size().width * 0.94))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().flex_1().truncate().text_sm().child(title.clone()))
                        .when(editable, |d| {
                            d.child(
                                Button::new("legacy-one-fields")
                                    .small()
                                    .label(label("legacy.fields.title"))
                                    .on_click(move |_, win, cx| {
                                        win.close_dialog(cx);
                                        let _ =
                                            edit.update(cx, |v, cx| v.options(Some(i), win, cx));
                                    }),
                            )
                        }),
                )
                .child(
                    div()
                        .id("legacy-current")
                        .overflow_y_scroll()
                        .max_h(win.viewport_size().height * 0.18)
                        .text_sm()
                        .children(applied.clone()),
                )
                .child(destination.clone());
            if let Some(title) = &source
                && let Some(view) = owner.upgrade()
            {
                let button = view.update(cx, |v, cx| v.source_button(Some(i), title.clone(), cx));
                d = d.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(label("ssh.auth"))
                        .child(button),
                );
            }
            d.child(
                div()
                    .text_sm()
                    .child(format!("{} ({count})", label("legacy.review.unmapped"))),
            )
            .child(
                div()
                    .id("unmapped-fields")
                    .max_h(win.viewport_size().height * 0.15)
                    .overflow_y_scroll()
                    .text_xs()
                    .child(warnings.clone()),
            )
        });
    }
}
