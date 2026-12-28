use super::*;
use itinavis_ui_components::ButtonGroup;

fn hint(key: &'static str, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(label(key))
}

fn section(cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .flex_shrink_0()
        .border_t_1()
        .border_color(cx.theme().border)
        .pt_3()
        .gap_2()
}

pub(in crate::remote) fn stage_name(stage: Stage) -> String {
    label(match stage {
        Stage::Resolve => "ssh.status.resolve",
        Stage::Network => "ssh.status.network",
        Stage::Gateway => "ssh.status.gateway",
        Stage::Handshake => "ssh.status.handshake",
        Stage::HostKey => "ssh.status.verify",
        Stage::Name => "ssh.status.name_login",
        Stage::Agent => "ssh.status.agent_login",
        Stage::Key => "ssh.status.key_login",
        Stage::Password => "ssh.status.password_login",
        Stage::Interactive => "ssh.authentication.interactive",
        Stage::SecondFactor => "ssh.status.factor",
        Stage::Forward(port) => return format!("{} {port}", label("ssh.forward.start")),
        Stage::Terminal => "ssh.status.terminal",
        Stage::Files => "ssh.status.files",
    })
}

fn copy(id: &'static str, caption: &'static str, text: String) -> Button {
    Button::new(id)
        .label(label(caption))
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        })
}

impl Attempt {
    pub(crate) fn tab_badge(&self) -> tabs::TabBadge {
        let state = if self.problem.is_some() {
            tabs::TabState::Failed
        } else if self.question().is_some() {
            tabs::TabState::Waiting
        } else {
            tabs::TabState::Connecting
        };
        let mode = self.request.prefs.mode.unwrap_or_default();
        tabs::TabBadge::server(
            self.request.storage.as_ref().map(Storage::protocol),
            mode != Mode::Terminal,
            mode != Mode::Files,
            state,
        )
    }

    pub(crate) fn title(&self) -> String {
        format!("{} · {}", self.request.tab_name(), self.status())
    }
    pub(crate) fn tab_tooltip(&self) -> String {
        let name = self.request.tab_name();
        let endpoint = self.request.title();
        // The badge already describes errors and prompts. Include the current
        // handshake stage only while a connection is in progress.
        let mut lines = vec![name];
        if lines[0] != endpoint {
            lines.push(endpoint);
        }
        if self.problem.is_none() && self.question().is_none() {
            lines.push(stage_name(self.stage));
        }
        lines.join("\n")
    }
    pub(in crate::remote) fn status(&self) -> String {
        if self.problem.is_some() {
            format!("! {}", label("tabs.status.connection_failed"))
        } else if self.question().is_some() {
            format!("? {}", label("ssh.prompt.needs_reply"))
        } else {
            format!("… {}", stage_name(self.stage))
        }
    }

    fn can_store_password(&self) -> bool {
        self.save
            || (self.request.profile.is_some()
                && self.request.options.user == self.request.original.effective_user())
    }

    fn prompt(&self, question: &Question, cx: &Context<Self>) -> AnyElement {
        let mut section = section(cx);
        let mut inputs = Vec::new();
        match &question.prompt {
            Prompt::AddToAgent { fingerprint } => {
                return section
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("agent.add_title")),
                    )
                    .child(div().text_color(cx.theme().link).child(fingerprint.clone()))
                    .child(label("agent.add_hint"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("agent-skip")
                                    .small()
                                    .label(label("agent.skip"))
                                    .on_click(cx.listener(|a, _, _, cx| a.reply(Answer::Skip, cx))),
                            )
                            .child(
                                Button::new("agent-add")
                                    .small()
                                    .primary()
                                    .label(label("agent.add"))
                                    .on_click(
                                        cx.listener(|a, _, _, cx| a.reply(Answer::AddToAgent, cx)),
                                    ),
                            ),
                    )
                    .into_any_element();
            }
            Prompt::AgentAddFailed => {
                return section
                    .child(label("agent.failed"))
                    .child(
                        Button::new("agent-continue")
                            .small()
                            .label(label("agent.continue"))
                            .on_click(cx.listener(|a, _, _, cx| a.reply(Answer::Skip, cx))),
                    )
                    .into_any_element();
            }
            Prompt::Host {
                algorithm,
                fingerprint,
            } => {
                return section
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("ssh.host_key.unknown")),
                    )
                    .child(label("ssh.host_key.verify"))
                    .child(algorithm.clone())
                    .child(div().text_color(cx.theme().link).child(fingerprint.clone()))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Button::new("ssh-trust")
                                    .small()
                                    .primary()
                                    .label(label("ssh.trust"))
                                    .on_click(
                                        cx.listener(|a, _, _, cx| a.reply(Answer::Trust, cx)),
                                    ),
                            )
                            .child(
                                copy("ssh-copy-fingerprint", "common.copy", fingerprint.clone())
                                    .xsmall()
                                    .ghost(),
                            ),
                    )
                    .into_any_element();
            }
            Prompt::ReplaceHost {
                previous,
                algorithm,
                fingerprint,
            } => {
                return section
                    .child(
                        div()
                            .text_color(cx.theme().danger)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("ssh.host_key.rotation")),
                    )
                    .child(label("ssh.host_key.rotation_hint"))
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("ssh.host_key.previous")),
                    )
                    .child(previous.clone())
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("ssh.host_key.unknown")),
                    )
                    .child(
                        div()
                            .text_color(cx.theme().link)
                            .child(format!("{algorithm} {fingerprint}")),
                    )
                    .child(
                        copy("ssh-copy-fingerprint", "common.copy", fingerprint.clone())
                            .xsmall()
                            .ghost(),
                    )
                    .child(
                        Checkbox::new("ssh-host-verified")
                            .label(label("ssh.host_key.verified"))
                            .checked(question.verified)
                            .on_change(cx.listener(|a, verified, _, cx| {
                                if let Some(q) = &mut a.pending {
                                    q.verified = *verified;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("ssh-replace-host")
                            .small()
                            .danger()
                            .label(label("ssh.host_key.replace"))
                            .disabled(!question.verified)
                            .on_click(cx.listener(|a, _, _, cx| {
                                if let Some(Question {
                                    prompt:
                                        Prompt::ReplaceHost {
                                            previous,
                                            fingerprint,
                                            ..
                                        },
                                    verified: true,
                                    ..
                                }) = a.question()
                                {
                                    a.reply(
                                        Answer::ReplaceHost {
                                            previous: previous.clone(),
                                            fingerprint: fingerprint.clone(),
                                        },
                                        cx,
                                    );
                                }
                            })),
                    )
                    .into_any_element();
            }
            Prompt::Choose(candidates) => {
                return section
                    .child(label("ssh.credentials.choose_key"))
                    .children(candidates.iter().enumerate().map(|(index, candidate)| {
                        let origin = match &candidate.method {
                            AuthMethod::Agent(Agent::OpenSsh) => "ssh.authentication.agent",
                            AuthMethod::Agent(Agent::Pageant) => "ssh.authentication.pageant",
                            AuthMethod::Key(path)
                                if path.to_str().is_some_and(|s| {
                                    s.starts_with(itinavis_ssh::MANAGED_PREFIX)
                                }) =>
                            {
                                "keyring.title"
                            }
                            _ => "ssh.keyfile",
                        };
                        let title = format!("{} · {}", label(origin), candidate.name);
                        Button::new(("ssh-choice", index))
                            .ghost()
                            .h_auto()
                            .py_1()
                            .w_full()
                            .accessibility_label(title.clone())
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .child(div().truncate().child(title))
                                    .children(
                                        candidate.fingerprint.clone().map(|fp| {
                                            div().whitespace_normal().text_xs().child(fp)
                                        }),
                                    ),
                            )
                            .on_click(
                                cx.listener(move |a, _, _, cx| a.reply(Answer::Choose(index), cx)),
                            )
                    }))
                    .when(
                        matches!(
                            self.request.method,
                            AuthMethod::Auto
                                | AuthMethod::PreferInteractive
                                | AuthMethod::PublicKey
                        ),
                        |d| {
                            d.child(
                                Button::new("ssh-skip")
                                    .small()
                                    .label(label("ssh.prompt.skip"))
                                    .on_click(cx.listener(|a, _, _, cx| a.reply(Answer::Skip, cx))),
                            )
                        },
                    )
                    .into_any_element();
            }
            Prompt::Password {
                key_rejected,
                second_factor,
            } => {
                if *key_rejected {
                    section = section.child(
                        div()
                            .text_color(cx.theme().danger)
                            .child(label("ssh.error.rejected_key")),
                    );
                }
                inputs.push(format!(
                    "{} · {}",
                    label(if *second_factor {
                        "ssh.status.factor"
                    } else {
                        "ssh.prompt.password_name"
                    }),
                    self.request.options.user
                ));
            }
            Prompt::UnlockVault(name) => {
                section = section.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{} · {name}", label("keyring.title"))),
                );
                section = section.child(hint("ssh.hints.unlock", cx));
                inputs.push(label("vault.master"));
            }
            Prompt::Passphrase { path, fingerprint } => {
                let source = if path
                    .to_str()
                    .is_some_and(|id| id.starts_with(itinavis_ssh::MANAGED_PREFIX))
                {
                    label("keyring.title")
                } else {
                    path.to_string_lossy().into_owned()
                };
                section = section
                    .child(div().truncate().child(source))
                    .children(fingerprint.clone().map(|fp| div().text_xs().child(fp)));
                section = section.child(hint("ssh.hints.passphrase", cx));
                inputs.push(label("ssh.credentials.passphrase"));
            }
            Prompt::Challenge {
                instructions,
                prompts,
            } => {
                section = section
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("ssh.prompt.server_request")),
                    )
                    .when(!instructions.is_empty(), |d| d.child(instructions.clone()))
                    .child(hint("ssh.hints.challenge", cx));
                inputs.clone_from(prompts);
            }
        }
        for (index, (name, field)) in inputs.into_iter().zip(&question.inputs).enumerate() {
            section = section
                .child(name.clone())
                .child(Input::new(field).id(("ssh-answer", index)).aria_label(name));
        }
        if matches!(question.prompt, Prompt::Passphrase { .. })
            || (self.can_store_password()
                && matches!(
                    question.prompt,
                    Prompt::Password {
                        second_factor: false,
                        ..
                    }
                ))
        {
            section = section.child(self.remember_scope(cx));
        } else if matches!(
            question.prompt,
            Prompt::Password {
                second_factor: false,
                ..
            }
        ) {
            section = section.child(hint("ssh.hints.save_profile", cx));
        }
        section
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("ssh-submit")
                            .small()
                            .primary()
                            .label(label("ssh.login"))
                            .on_click(cx.listener(|a, _, _, cx| a.submit(cx))),
                    )
                    .when(
                        matches!(
                            question.prompt,
                            Prompt::Passphrase { .. } | Prompt::UnlockVault(_)
                        ) && matches!(
                            self.request.method,
                            AuthMethod::Auto
                                | AuthMethod::PreferInteractive
                                | AuthMethod::PublicKey
                        ),
                        |d| {
                            d.child(
                                Button::new("ssh-skip")
                                    .small()
                                    .label(label("ssh.prompt.skip"))
                                    .on_click(cx.listener(|a, _, _, cx| a.reply(Answer::Skip, cx))),
                            )
                        },
                    ),
            )
            .into_any_element()
    }

    fn remember_scope(&self, cx: &Context<Self>) -> AnyElement {
        use crate::controls::{Radio, RadioGroup};
        let scopes = [
            (Lifetime::Once, "ssh.prompt.once"),
            (Lifetime::Process, "ssh.prompt.process"),
            (Lifetime::Protected, "ssh.prompt.protected"),
        ];
        let key = self.identity.is_some() || matches!(self.request.method, AuthMethod::Key(_));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .py_1()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label(if key {
                        "ssh.credentials.remember_key"
                    } else {
                        "ssh.credentials.remember_password"
                    })),
            )
            .child(
                RadioGroup::horizontal("ssh-save-scope")
                    .selected_index(scopes.iter().position(|(scope, _)| *scope == self.scope))
                    .children(
                        scopes
                            .into_iter()
                            .filter(|(scope, _)| scope.is_supported())
                            .map(|(scope, key)| {
                                let caption = if scope == Lifetime::Protected {
                                    profiles::vault::system_label().unwrap_or(key)
                                } else {
                                    key
                                };
                                Radio::new(key).label(label(caption))
                            }),
                    )
                    .on_change(cx.listener(move |a, i: &usize, win, cx| {
                        a.scope = scopes[*i].0;
                        if let Some(secret) = &mut a.secret {
                            secret.scope = a.scope;
                        }
                        a.focus_question(win, cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn key_actions(&self, cx: &Context<Self>) -> Div {
        let picker = Button::new("ssh-use-key")
            .flex_shrink_1()
            .min_w_0()
            .label(label("ssh.credentials.pick_key"))
            .on_click(cx.listener(|a, _, win, cx| a.pick_key(win, cx)));
        let vault = Button::new("ssh-use-saved-key")
            .flex_shrink_1()
            .min_w_0()
            .label(label("keyring.title"))
            .selected(!matches!(self.saved_keys, SavedKeys::Closed))
            .loading(matches!(self.saved_keys, SavedKeys::Loading { .. }))
            .on_click(cx.listener(|a, _, _, cx| a.toggle_saved_keys(cx)));
        let row = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                ButtonGroup::new("ssh-key-sources")
                    .small()
                    .child(picker)
                    .child(vault),
            )
            .child(hint("ssh.hints.key_sources", cx));
        match &self.saved_keys {
            SavedKeys::Closed | SavedKeys::Loading { .. } => row,
            SavedKeys::Open(Err(key)) => {
                row.child(div().text_color(cx.theme().danger).child(label(key)))
            }
            SavedKeys::Open(Ok(keys)) if keys.is_empty() => {
                row.child(hint("ssh.hints.empty_keys", cx))
            }
            SavedKeys::Open(Ok(keys)) => row.child(
                div()
                    .id("ssh-saved-keys")
                    .max_h(rems(12.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(keys.iter().map(|(path, name)| {
                        let path = path.clone();
                        Button::new(SharedString::from(path.to_string_lossy().into_owned()))
                            .small()
                            .label(name.clone())
                            .on_click(cx.listener(move |a, _, win, cx| {
                                a.retry(AuthMethod::Key(path.clone()), win, cx)
                            }))
                    })),
            ),
        }
    }

    fn change_method(&self, cx: &Context<Self>) -> Div {
        let password = !self.choices.known || self.choices.password;
        let key = !self.choices.known || self.choices.key;
        let interactive = !self.choices.known || self.choices.interactive;
        let method = |id: &'static str, title: &'static str, method: AuthMethod| {
            Button::new(id)
                .small()
                .flex_shrink_1()
                .min_w_0()
                .label(label(title))
                .on_click(cx.listener(move |a, _, win, cx| a.retry(method.clone(), win, cx)))
        };
        let row = || div().flex().flex_col().gap_1();
        section(cx)
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label("ssh.prompt.switch_method")),
            )
            .child(
                row()
                    .child(label("ssh.prompt.change_user"))
                    .child(
                        Input::new(&self.user)
                            .id("ssh-new-user")
                            .small()
                            .aria_label(label("ssh.prompt.change_user")),
                    )
                    .when_some(self.retry_error, |d, error| {
                        d.child(
                            div()
                                .id("ssh-retry-error")
                                .test_support()
                                .text_color(cx.theme().danger)
                                .child(label(error)),
                        )
                    }),
            )
            .when(key, |d| d.child(self.key_actions(cx)))
            .when(password || interactive, |d| {
                d.child(
                    row()
                        .child(
                            ButtonGroup::new("ssh-dialogue")
                                .small()
                                .when(password, |g| {
                                    g.child(method(
                                        "ssh_only_password",
                                        "ssh.prompt.password_name",
                                        AuthMethod::Password,
                                    ))
                                })
                                .when(interactive, |g| {
                                    g.child(method(
                                        "ssh_interactive",
                                        "ssh.prompt.prompts_name",
                                        AuthMethod::Interactive,
                                    ))
                                }),
                        )
                        .child(hint(
                            if interactive {
                                "ssh.hints.retry_prompts"
                            } else {
                                "ssh.hints.retry_password"
                            },
                            cx,
                        )),
                )
            })
            .when(key, |d| {
                d.child(
                    row()
                        .child(
                            ButtonGroup::new("ssh-agents")
                                .small()
                                .child(method(
                                    "ssh_agent",
                                    "ssh.authentication.agent",
                                    AuthMethod::Agent(Agent::OpenSsh),
                                ))
                                .when(Agent::Pageant.is_supported(), |g| {
                                    g.child(method(
                                        "ssh_pageant",
                                        "ssh.authentication.pageant",
                                        AuthMethod::Agent(Agent::Pageant),
                                    ))
                                }),
                        )
                        .child(hint("ssh.hints.agent", cx))
                        .when(Agent::Pageant.is_supported(), |r| {
                            r.child(hint("ssh.hints.pageant", cx))
                        }),
                )
            })
            .child(
                row()
                    .child(div().flex().child(method(
                        "ssh.authentication.auto",
                        "ssh.authentication.auto",
                        AuthMethod::Auto,
                    )))
                    .child(hint("ssh.hints.retry_auto", cx)),
            )
    }

    fn edit_button(cx: &Context<Self>) -> Button {
        Button::new("ssh-edit")
            .small()
            .flex_shrink_1()
            .min_w_0()
            .label(label("ssh.prompt.edit"))
            .on_click(cx.listener(|a, _, win, cx| a.edit(win, cx)))
    }

    fn error_actions(&self, report: String, cx: &Context<Self>) -> Div {
        // A failed retry can end before it reaches authentication. Only offer
        // to forget a credential matching the current key or server account.
        let can_forget = self.previous.as_ref().is_some_and(|previous| {
            if let Some(identity) = &self.identity {
                return identity == previous;
            }
            self.request
                .profile
                .is_some_and(|id| LoginKey::new(id, &self.request.options, None, None) == *previous)
        });
        div()
            .flex()
            .gap_2()
            .items_center()
            .flex_wrap()
            .when(self.request.storage.is_none(), |d| {
                d.child(
                    Button::new("ssh-retry")
                        .small()
                        .primary()
                        .label(label("drives.retry"))
                        .on_click(
                            cx.listener(|a, _, win, cx| a.retry(a.request.method.clone(), win, cx)),
                        ),
                )
            })
            .child(
                ButtonGroup::new("ssh-error-tools")
                    .small()
                    .child(Self::edit_button(cx))
                    .child(
                        copy("ssh-copy-error", "ssh.prompt.copy_report", report)
                            .min_w_0()
                            .flex_shrink_1(),
                    ),
            )
            .when(can_forget && self.can_change_method(), |d| {
                d.child(
                    Button::new("ssh-forget")
                        .small()
                        .ghost()
                        .label(label(if self.identity.is_some() {
                            "ssh.credentials.drop_passphrase"
                        } else {
                            "ssh.credentials.drop_password"
                        }))
                        .on_click(cx.listener(|a, _, win, cx| a.confirm_forget(win, cx))),
                )
            })
    }

    fn confirm_forget(&self, win: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let key = self.previous.clone();
        let title = if self.identity.is_some() {
            "ssh.credentials.forget_key"
        } else {
            "ssh.credentials.forget"
        };
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let key = key.clone();
            dialog
                .confirm()
                .title(label(title))
                .footer(buttons("vault.remove"))
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |a, cx| {
                        if a.previous == key {
                            a.forget(cx);
                        }
                    });
                    true
                })
        });
    }

    fn forget(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.previous.take() {
            let job = cx.background_spawn(async move { key.forget() });
            cx.spawn(async move |owner, cx| {
                if job.await.is_err() {
                    let _ = owner.update(cx, |a, cx| {
                        a.retry_error = Some("vault.error");
                        cx.notify()
                    });
                }
            })
            .detach();
            cx.notify();
        }
    }
}

impl Render for Attempt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut kind = match self.request.prefs.mode.unwrap_or_default() {
            Mode::Files => "SFTP",
            Mode::Terminal => "SSH",
            Mode::Both => "SSH + SFTP",
        };
        let storage = self.request.storage.is_some();
        if storage {
            kind = "";
        }
        let problem = self.problem;
        let stage = stage_name(self.stage);
        let ask = self.question().is_some();
        let trust = matches!(
            self.question().map(|p| &p.prompt),
            Some(
                Prompt::Host { .. }
                    | Prompt::ReplaceHost { .. }
                    | Prompt::AddToAgent { .. }
                    | Prompt::AgentAddFailed
            )
        );
        let change_method = self.can_change_method();
        let entering = !storage
            && !trust
            && problem.is_none()
            && matches!(
                self.stage,
                Stage::Name
                    | Stage::Agent
                    | Stage::Key
                    | Stage::Password
                    | Stage::Interactive
                    | Stage::SecondFactor
            );
        let report = self
            .progress
            .iter()
            .copied()
            .map(stage_name)
            .chain(problem.map(label))
            .chain(self.blocked_key.iter().flat_map(|key| {
                [
                    label(key.reason),
                    key.fingerprint.clone(),
                    label(key.guidance),
                ]
            }))
            .collect::<Vec<_>>()
            .join(" → ");
        let mut title = self.request.title();
        if !self.request.original.name.is_empty() {
            title = format!("{} · {title}", self.request.original.name);
        }
        div()
            .id("ssh-login")
            .test_support()
            .overflow_y_scroll()
            .size_full()
            .p_3()
            .text_sm()
            .bg(cx.theme().background)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .min_w_0()
                    .max_w(rems(42.))
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().link)
                                    .child(kind),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{} s", self.started.elapsed().as_secs())),
                            )
                            .child(
                                Button::new("ssh-cancel")
                                    .small()
                                    .ghost()
                                    .label(label(if problem.is_some() {
                                        "tabs.close"
                                    } else {
                                        "common.cancel"
                                    }))
                                    .on_click(cx.listener(|a, _, win, cx| a.cancel(win, cx))),
                            ),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_color(cx.theme().muted_foreground).child(stage))
                    .when_some(problem, |d, key| {
                        d.child(
                            div()
                                .id("ssh-error")
                                .test_support()
                                .text_color(cx.theme().danger)
                                .child(label(if storage { "ssh.error.storage" } else { key })),
                        )
                    })
                    .when_some(self.blocked_key.as_ref(), |d, key| {
                        d.child(
                            div()
                                .id("ssh-host-block")
                                .test_support()
                                .flex()
                                .flex_col()
                                .items_start()
                                .gap_2()
                                .child(label(key.reason))
                                .child(label("ssh.host_key.presented"))
                                .child(
                                    div()
                                        .text_color(cx.theme().link)
                                        .child(key.fingerprint.clone()),
                                )
                                .child(
                                    copy(
                                        "ssh-copy-fingerprint",
                                        "common.copy",
                                        key.fingerprint.clone(),
                                    )
                                    .xsmall(),
                                )
                                .child(label(key.guidance)),
                        )
                    })
                    .when(problem.is_some(), |d| {
                        d.child(self.error_actions(report, cx))
                    })
                    .when_some(self.question(), |d, q| d.child(self.prompt(q, cx)))
                    .when(change_method || entering, |d| {
                        d.child(
                            Checkbox::new("ssh-remember-method")
                                .checked(self.save)
                                .label(label("ssh.prompt.remember_method"))
                                .on_change(cx.listener(|a, v, _, cx| {
                                    a.save = *v;
                                    cx.notify();
                                })),
                        )
                    })
                    .when(
                        entering
                            && !ask
                            && self.secret.is_some()
                            && (self.can_store_password() || self.identity.is_some()),
                        |d| d.child(self.remember_scope(cx)),
                    )
                    .when(change_method, |d| d.child(self.change_method(cx)))
                    .when(ask && !trust, |d| {
                        d.child(div().flex().child(Self::edit_button(cx)))
                    }),
            )
    }
}
