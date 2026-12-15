use super::*;
use gpui_kit::{Div, InteractiveElement, StatefulInteractiveElement};

#[derive(Default)]
pub(super) struct Summary<'a> {
    pub ready: usize,
    pub attention: usize,
    pub unknown: usize,
    pub omitted: std::collections::BTreeMap<&'static str, usize>,
    pub fields: std::collections::BTreeMap<&'a str, usize>,
}

impl Plan {
    pub(super) fn summary(&self) -> Summary<'_> {
        let mut summary = Summary::default();
        for row in self.rows.iter().filter(|r| r.checked) {
            if row.reason.is_none() {
                summary.ready += 1;
            } else {
                summary.attention += 1;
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

impl Preview {
    pub(super) fn overview(&self, win: &mut Window, cx: &mut Context<Self>) {
        let Summary {
            ready,
            attention,
            unknown,
            omitted,
            fields,
        } = self.plan.summary();
        let status = format!(
            "{} {}/{} · {} {} · {} {}",
            label("legacy_selected"),
            ready + attention,
            self.plan.rows.len(),
            label("legacy_ready"),
            ready,
            label("legacy_attention"),
            attention
        );
        let skipped = self.plan.plugin_notice();
        let mut excluded = self.plan.excluded.join(", ");
        if self.plan.unknown_sections > 0 {
            excluded.push_str(&format!(" (+{})", self.plan.unknown_sections));
        }
        let mut fields = fields
            .into_iter()
            .map(|(name, n)| (name.to_owned(), n))
            .collect::<Vec<_>>();
        if unknown > 0 {
            fields.push((label("legacy_unknown_names"), unknown));
        }
        fields.sort_by_key(|(_, n)| *n);
        let omitted = omitted
            .into_iter()
            .map(|(key, n)| format!("{} ({n})", label(key)))
            .collect::<Vec<_>>()
            .join(", ");
        let owner = cx.weak_entity();
        win.open_dialog(cx, move |d, win, _| {
            let edit = owner.clone();
            d.title(label("legacy_overview"))
                .width(px(820.).min(win.viewport_size().width * 0.94))
                .margin_top(win.viewport_size().height * 0.06)
                .child(status.clone())
                .when_some(skipped.clone(), |d, notice| {
                    d.child(div().text_sm().child(notice))
                })
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .text_sm()
                                .child(label("legacy_manual")),
                        )
                        .child(
                            Button::new("legacy-summary-fields")
                                .small()
                                .label(label("legacy_fields"))
                                .on_click(move |_, win, cx| {
                                    win.close_dialog(cx);
                                    let _ = edit.update(cx, |v, cx| v.options(None, win, cx));
                                }),
                        ),
                )
                .when(!omitted.is_empty(), |d| {
                    d.child(
                        div()
                            .text_sm()
                            .child(format!("{} · {omitted}", label("legacy_omitted"))),
                    )
                })
                .when(!excluded.is_empty(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .child(format!("{} · {excluded}", label("legacy_global"))),
                    )
                })
                .child(div().text_sm().child(label("legacy_unmapped")))
                .child(
                    div()
                        .id("legacy-unmapped")
                        .max_h(
                            (win.viewport_size().height * 0.88 - win.rem_size() * 18.).max(px(96.)),
                        )
                        .overflow_y_scroll()
                        .text_xs()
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
            (label("legacy_auth_original"), String::new()),
            (label("ssh_agent"), "ssh_agent".to_string()),
        ];
        for method in [
            "ssh_public_auto",
            "ssh_prompts_auto",
            "ssh_interactive",
            "ssh_only_password",
            "ssh_only_name",
        ] {
            sources.push((label(method), method.to_owned()));
        }
        if cfg!(windows) {
            sources.push((label("ssh_pageant"), "ssh_pageant".to_string()));
        }
        sources.extend(
            self.identities
                .iter()
                .map(|(name, id)| (format!("{} · {name}", label("keyring_title")), id.clone())),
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
                        label("legacy_auth_original")
                    } else {
                        self.source_name(profile)
                    },
                )
            });
        let mut source = selected
            .next()
            .unwrap_or_else(|| label("legacy_auth_original"));
        if selected.any(|s| s != source) {
            source = label("legacy_mixed");
        }
        div()
            .flex()
            .gap_2()
            .items_center()
            .text_xs()
            .child(label(if self.issues_only {
                "legacy_sources_filtered"
            } else {
                "legacy_sources"
            }))
            .child(self.source_button(None, source, cx))
    }

    fn source_name(&self, p: &Profile) -> String {
        self.identities
            .iter()
            .find(|(_, id)| id == &p.private_key)
            .map(|(name, _)| format!("{} · {name}", label("keyring_title")))
            .unwrap_or_else(|| label(p.agent.as_deref().unwrap_or("ssh_password_key")))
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
                source = Some(self.source_name(profile));
                applied.push(format!(
                    "{} · {}{}",
                    label("user"),
                    if profile.user.is_empty() {
                        format!(
                            "{} · {}",
                            label("legacy_os_login"),
                            profile.effective_user()
                        )
                    } else {
                        profile.user.clone()
                    },
                    if report.inherited && !profile.user.is_empty() {
                        format!(" ({})", label("legacy_inherited"))
                    } else {
                        String::new()
                    }
                ));
                let mut terminal = vec![];
                if let Some(term) = prefs.emulation {
                    terminal.push(term.term().to_string());
                }
                if let Some(colors) = prefs.scheme() {
                    terminal.push(label(colors.key()));
                }
                if prefs.cols.is_some() || prefs.rows.is_some() {
                    let axis =
                        |n: Option<u32>| n.map_or_else(|| "·".to_string(), |n| n.to_string());
                    terminal.push(format!("{}×{}", axis(prefs.cols), axis(prefs.rows)));
                }
                if let Some(lines) = prefs.scrollback {
                    terminal.push(format!("{} {lines}", label("server_scrollback")));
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
                        label("server_keymap"),
                        keymap_text(Some(keys))
                    ));
                }
                if let Some(mode) = prefs.logging {
                    terminal.push(format!(
                        "{} · {}",
                        label("server_logging"),
                        label(mode.label())
                    ));
                }
                if let Some(retries) = prefs.keepalive_max {
                    terminal.push(format!("{} {retries}", label("server_keepalive_max")));
                }
                if let Some(family) = prefs.address_family {
                    terminal.push(if family == 0 {
                        label("server_ip_auto")
                    } else {
                        format!("IPv{family}")
                    });
                }
                for (key, enabled) in [
                    ("server_nodelay", prefs.nodelay),
                    ("server_compression", prefs.compression),
                ] {
                    if let Some(value) = enabled {
                        terminal.push(format!(
                            "{} · {}",
                            label(key),
                            label(if value {
                                "server_option_on"
                            } else {
                                "server_option_off"
                            })
                        ));
                    }
                }
                for (key, value) in [
                    ("base_text", prefs.foreground),
                    ("base_bg", prefs.background),
                ] {
                    if let Some(rgb) = value {
                        terminal.push(format!("{} #{rgb:06X}", label(key)));
                    }
                }
                if prefs.ansi_colors.is_some() {
                    terminal.push(label("legacy_ansi"));
                }
                if let Some(n) = prefs.keepalive_secs {
                    terminal.push(format!("{} {n}", label("server_keepalive")));
                }
                if let Some(n) = prefs.connect_timeout_secs {
                    terminal.push(format!("{} {n}", label("server_timeout")));
                }
                if !prefs.forwards.is_empty() {
                    applied.push(super::super::network::summary(&prefs.forwards));
                    applied.push(label("legacy_forwards_hint"));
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
                label("legacy_omitted"),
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
        let owner = cx.weak_entity();
        win.open_dialog(cx, move |d, win, cx| {
            let edit = owner.clone();
            let mut d = d
                .title(label("legacy_review"))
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
                                    .label(label("legacy_fields"))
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
                        .max_h(win.viewport_size().height * 0.24)
                        .text_sm()
                        .children(applied.clone()),
                );
            if let Some(title) = &source
                && let Some(view) = owner.upgrade()
            {
                let button = view.update(cx, |v, cx| v.source_button(Some(i), title.clone(), cx));
                d = d.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(label("ssh_auth"))
                        .child(button),
                );
            }
            d.child(
                div()
                    .text_sm()
                    .child(format!("{} ({count})", label("legacy_unmapped"))),
            )
            .child(
                div()
                    .id("unmapped-fields")
                    .max_h(win.viewport_size().height * 0.24)
                    .overflow_y_scroll()
                    .text_xs()
                    .child(warnings.clone()),
            )
        });
    }
}
