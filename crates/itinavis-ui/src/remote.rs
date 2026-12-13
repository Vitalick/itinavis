mod profiles;

use super::*;
use commands::buttons;
use itinavis_ssh::{ConnectError, Options, connect};

impl Workspace {
    pub(super) fn connect_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.connect_at(None, window, cx);
    }

    pub(super) fn connect_at(
        &self,
        tab: Option<tabs::TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connecting {
            return;
        }
        profiles::ConnectionForm::open(
            settings::config_file("ssh-profiles.json"),
            cx.weak_entity(),
            tab,
            window,
            cx,
        );
    }

    fn start_connection(
        &mut self,
        options: Options,
        profile: Option<String>,
        scheme: Option<itinavis_terminal::Scheme>,
        tab: Option<tabs::TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connecting {
            return;
        }
        self.connecting = true;
        self.notice = None;
        cx.notify();
        let title = format!("{}@{}:{}", options.user, options.host, options.port);
        let job = cx.background_spawn(async move {
            let result = connect(options.clone());
            (result, options)
        });
        cx.spawn_in(window, async move |owner, cx| {
            let (result, options) = job.await;
            let _ = owner.update_in(cx, |w, win, cx| {
                w.connecting = false;
                match result {
                    Ok(session) => {
                        w.dismiss_preview();
                        if w.mode == view::WorkMode::Files {
                            w.mode = view::WorkMode::Both;
                        }
                        let id = if let Some(from) = tab {
                            let anchor = if w.files.contains_key(&from) {
                                from
                            } else {
                                w.active
                            };
                            w.create_tab(anchor, Some(session.folder), win, cx);
                            w.active
                        } else {
                            let id = w.split_leaf(w.active, SplitAxis::Columns);
                            w.add_files(id, session.folder, win, cx);
                            id
                        };
                        w.expanded = w.mode == view::WorkMode::Ssh;
                        w.files[&id]
                            .pane
                            .update(cx, |p, cx| p.set_server_name(title.clone(), cx));
                        let bookmarks = bookmarks::Scope::remote(profile, &options, cx);
                        let parent = cx.weak_entity();
                        let shell = cx.new(|cx| Shell::new(session.terminal, title, parent, cx));
                        let scheme = scheme.unwrap_or(w.settings.scheme);
                        shell.update(cx, |s, cx| s.set_scheme(scheme, cx));
                        if let Some(slot) = w.files.get_mut(&id) {
                            slot.shell = Some(shell);
                            slot.bookmarks = bookmarks;
                        }
                        w.activate(id, cx);
                        if w.expanded {
                            w.focus_command(win, cx);
                        } else {
                            win.focus(&w.focus, cx);
                        }
                    }
                    Err(ConnectError::UnknownKey(key)) => {
                        let owner = cx.weak_entity();
                        let detail = format!("{}\n{title}\n{key}", label("verify_key"));
                        win.open_alert_dialog(cx, move |dialog, _, _| {
                            let mut retry = options.clone();
                            let profile = profile.clone();
                            retry.trusted_fingerprint = Some(key.clone());
                            let owner = owner.clone();
                            dialog
                                .confirm()
                                .title(label("unknown_key"))
                                .description(detail.clone())
                                .button_props(buttons("trust"))
                                .on_ok(move |_, win, cx| {
                                    let _ = owner.update(cx, |w, cx| {
                                        w.start_connection(
                                            retry.clone(),
                                            profile.clone(),
                                            scheme,
                                            tab,
                                            win,
                                            cx,
                                        )
                                    });
                                    true
                                })
                        });
                    }
                    Err(e) => {
                        w.notice = Some(match e {
                            ConnectError::ChangedKey(key) => {
                                format!("{} · {title} · {key}", label("changed_key"))
                            }
                            ConnectError::Authentication => label("auth_failed"),
                            _ => format!("{} · {title} · {e}", label("connection_error")),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show_shell_files(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(shell) = self.shell() {
            self.expanded = false;
            self.dismiss_preview();
            if let Some(path) = shell.update(cx, |s, cx| s.follow(self.active, cx)) {
                self.update_pane(cx, |p, cx| p.go_to(path, cx));
            }
            win.focus(&self.focus, cx);
            cx.notify();
        }
    }
    fn toggle_full(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.expanded = !self.expanded;
        if self.expanded {
            self.dismiss_operations();
            self.focus_command(win, cx);
        } else {
            win.focus(&self.focus, cx);
        }
        cx.notify();
    }
    pub(super) fn terminal_area(&self, shell: &Entity<Shell>, cx: &Context<Self>) -> AnyElement {
        let title = shell.read(cx).title.clone();
        let expanded = self.expanded;
        div()
            .capture_key_down(cx.listener(|w, e: &KeyDownEvent, win, cx| {
                let key = &e.keystroke;
                if key.modifiers.control && key.modifiers.alt && key.key == "l" {
                    w.environment_dialog(view::Purpose::Startup, win, cx);
                    cx.stop_propagation();
                } else if key.modifiers.control && key.modifiers.shift {
                    match key.key.as_str() {
                        "p" => w.colors_dialog(win, cx),
                        "l" => w.environment_dialog(view::Purpose::Current, win, cx),
                        "enter" => w.toggle_full(win, cx),
                        "f" => w.show_shell_files(win, cx),
                        "up" => {
                            w.expanded = false;
                            win.focus(&w.focus, cx);
                            cx.notify();
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .h_9()
                    .px_3()
                    .bg(cx.theme().sidebar)
                    .child(div().min_w_0().flex_1().truncate().text_sm().child(title))
                    .when(expanded, |d| d.child(self.view_menu(cx)))
                    .when(!expanded, |d| {
                        d.child(
                            Button::new("shell-colors")
                                .small()
                                .ghost()
                                .label(label("view_colors"))
                                .tooltip("Ctrl+Shift+P")
                                .on_click(cx.listener(|w, _, win, cx| w.colors_dialog(win, cx))),
                        )
                    })
                    .child(
                        Button::new("shell-files")
                            .small()
                            .ghost()
                            .label(label("shell_files"))
                            .tooltip(format!("{}  Ctrl+Shift+F", label("shell_files_hint")))
                            .on_click(cx.listener(|w, _, win, cx| {
                                w.show_shell_files(win, cx);
                            })),
                    )
                    .when(!expanded, |d| {
                        d.child(
                            Button::new("shell-cd")
                                .small()
                                .ghost()
                                .label(label("shell_cd"))
                                .tooltip(label("shell_cd_hint"))
                                .on_click(cx.listener(|w, _, win, cx| {
                                    if let Some(shell) = w.shell() {
                                        let path = w.active_pane(cx).folder().path.clone();
                                        shell.update(cx, |s, cx| s.cd(&path, cx));
                                        win.focus(&shell.read(cx).focus.clone(), cx);
                                    }
                                })),
                        )
                    })
                    .child(
                        Button::new("full")
                            .small()
                            .ghost()
                            .label(label(if expanded { "restore" } else { "maximize" }))
                            .tooltip("Ctrl+Shift+Enter")
                            .on_click(cx.listener(|w, _, win, cx| {
                                w.toggle_full(win, cx);
                            })),
                    ),
            )
            .child(div().flex_1().min_h_0().child(shell.clone()))
            .into_any_element()
    }
}
