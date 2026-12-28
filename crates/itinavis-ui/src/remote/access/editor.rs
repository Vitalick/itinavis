use super::*;

struct Editor {
    // A Tools submenu can open the editor without a manager window. Keep
    // its owner alive until a successful change has refreshed native menus.
    owner: Entity<AccessManager>,
    previous: Option<Account>,
    title: Entity<InputState>,
    user: Entity<InputState>,
    key: Entity<InputState>,
    password: Entity<InputState>,
    method: Method,
    password_only: bool,
    error: Option<&'static str>,
}

impl AccessManager {
    pub(super) fn edit(&self, i: Option<usize>, win: &mut Window, cx: &mut Context<Self>) {
        self.open_editor(i, false, win, cx);
    }
    pub(super) fn change_password(&self, win: &mut Window, cx: &mut Context<Self>) {
        self.open_editor(self.selected, true, win, cx);
    }
    fn open_editor(
        &self,
        index: Option<usize>,
        password_only: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Entries::Accounts(accounts) = &self.entries else {
            return;
        };
        let previous = index.map(|i| accounts[i].clone());
        let owner = cx.entity();
        let editor = cx.new(|cx| {
            let mut field =
                |value: String| cx.new(|cx| InputState::new(win, cx).default_value(value));
            Editor {
                owner,
                title: field(
                    previous
                        .as_ref()
                        .map(|a| a.title.clone())
                        .unwrap_or_default(),
                ),
                user: field(
                    previous
                        .as_ref()
                        .map(|a| a.user.clone())
                        .unwrap_or_default(),
                ),
                key: field(previous.as_ref().map(|a| a.key.clone()).unwrap_or_default()),
                method: previous.as_ref().map(|a| a.method).unwrap_or_default(),
                password: cx.new(|cx| InputState::new(win, cx).masked(true)),
                previous,
                password_only,
                error: None,
            }
        });
        let name = if password_only {
            "ssh.access.change"
        } else {
            "ssh.access.accounts"
        };
        win.open_dialog(cx, move |d, _, _| {
            d.title(label(name)).width(px(490.)).child(editor.clone())
        });
    }
}

impl Editor {
    fn save(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let read = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let a = Account {
            title: read(&self.title),
            user: read(&self.user),
            method: self.method,
            key: if self.method == Method::Key {
                read(&self.key)
            } else {
                String::new()
            },
            reference: None,
        };
        let password = Zeroizing::new(self.password.read(cx).value().to_string());
        if self.password_only && password.is_empty() {
            self.error = Some("ssh.access.new_password_required");
            self.password.update(cx, |field, cx| field.focus(win, cx));
            cx.notify();
            return;
        }
        match credentials::save(self.previous.as_ref(), Some((a, password))) {
            Ok(rows) => {
                self.password
                    .update(cx, |field, cx| field.set_value("", win, cx));
                self.owner
                    .update(cx, |v, cx| v.accounts_result(Ok(rows), cx));
                win.close_dialog(cx);
            }
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        let method = self.method;
        let key = self.key.clone();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .when(self.password_only, |d| {
                let title = self.title.read(cx).value();
                d.child(
                    div()
                        .id("account-name")
                        .role(Role::Label)
                        .test_support()
                        .aria_label(title.clone())
                        .child(title),
                )
            })
            .when(!self.password_only, |d| {
                d.child(label("ssh.access.title"))
                    .child(
                        Input::new(&self.title)
                            .id("account-title")
                            .aria_label(label("ssh.access.title")),
                    )
                    .child(label("ssh.user"))
                    .child(
                        Input::new(&self.user)
                            .id("account-user")
                            .aria_label(label("ssh.user")),
                    )
                    .child(label("ssh.access.method"))
                    .child(
                        Button::new("account-method")
                            .label(label(method.label()))
                            .dropdown_caret(true)
                            .dropdown_menu(move |mut menu, _, _| {
                                for m in Method::ALL {
                                    let owner = owner.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(label(m.label()))
                                            .checked(method == m)
                                            .disabled(
                                                m == Method::Password
                                                    && !profiles::vault::Lifetime::Protected
                                                        .is_supported(),
                                            )
                                            .on_click(move |_, _, cx| {
                                                let _ = owner.update(cx, |e, cx| {
                                                    e.method = m;
                                                    cx.notify();
                                                });
                                            }),
                                    );
                                }
                                menu
                            }),
                    )
            })
            .when(method == Method::Password, |d| {
                d.child(label("ssh.password"))
                    .child(
                        Input::new(&self.password)
                            .id("account-secret")
                            .aria_label(label("ssh.password")),
                    )
                    .when(
                        !self.password_only
                            && self.previous.as_ref().is_some_and(|a| {
                                a.method == Method::Password
                                    && a.user == self.user.read(cx).value().trim()
                            }),
                        |d| d.child(label("ssh.access.keep")),
                    )
            })
            .when(method == Method::Key, |d| {
                d.child(
                    Input::new(&self.key)
                        .id("account-key")
                        .aria_label(label("ssh.keyfile")),
                )
                .child(
                    Button::new("account-pick")
                        .label(label("ssh.credentials.pick_key"))
                        .on_click(move |_, win, cx| key_picker::pick_for_input(&key, win, cx)),
                )
            })
            .when_some(self.error, |d, error| {
                d.child(access_error("account-error", error, cx))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("account-cancel")
                            .label(label("common.cancel"))
                            .on_click(|_, win, cx| win.close_dialog(cx)),
                    )
                    .child(
                        Button::new("account-save")
                            .primary()
                            .label(label("ssh.access.save"))
                            .on_click(cx.listener(|e, _, win, cx| e.save(win, cx))),
                    ),
            )
    }
}
