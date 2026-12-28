use super::*;
use crate::controls::Checkbox;
use gpui_kit::component::menu::PopupMenuItem;
use itinavis_ui_components::DropdownMenu;

impl ConnectionForm {
    fn select<T: Copy + PartialEq + 'static>(
        id: &'static str,
        current: T,
        items: Vec<(T, String)>,
        change: impl Fn(&mut Self, T, &mut Window, &mut Context<Self>) + Copy + 'static,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let owner = cx.weak_entity();
        let caption = items
            .iter()
            .find(|(v, _)| *v == current)
            .map(|(_, s)| s.clone())
            .unwrap_or_default();
        Button::new(id)
            .small()
            .dropdown_caret(true)
            .label(caption)
            .dropdown_menu(move |mut menu, _, _| {
                for (value, title) in &items {
                    let v = *value;
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(title.clone())
                            .checked(v == current)
                            .on_click(move |_, win, cx| {
                                let _ = owner.update(cx, |form, cx| {
                                    change(form, v, win, cx);
                                    form.error = None;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu.scrollable(true)
            })
    }
}
impl Render for ConnectionForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let key = self.key.clone();
        let kinds = Kind::all()
            .filter(|k| k.available() || *k == self.kind)
            .map(|k| (k, k.title()))
            .collect();
        let row = |name: &'static str| {
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(div().w(rems(11.)).flex_shrink_0().child(label(name)))
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .child(row("ssh.quick.protocol").child(Self::select(
                "quick-protocol",
                self.kind,
                kinds,
                |form, kind, win, cx| {
                    if matches!(kind, Kind::Stream(_)) && form.stream.is_none() {
                        form.stream = Some(StreamFields::for_connection(win, cx));
                    }
                    let p = form.port.read(cx).value();
                    if p.is_empty() || p.parse::<u16>().ok() == Some(form.kind.port()) {
                        form.port.update(cx, |f, cx| {
                            f.set_value(
                                if kind.port() == 0 {
                                    String::new()
                                } else {
                                    kind.port().to_string()
                                },
                                win,
                                cx,
                            )
                        });
                    }
                    form.kind = kind;
                },
                cx,
            )))
            .when(self.kind.uses_host(), |d| {
                d.child(
                    row("ssh.host")
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&self.host)
                                    .id("ssh.host")
                                    .small()
                                    .aria_label(label("ssh.host")),
                            ),
                        )
                        .child(label("ssh.port"))
                        .child(
                            div().w(rems(5.)).child(
                                Input::new(&self.port)
                                    .id("ssh.port")
                                    .small()
                                    .aria_label(label("ssh.port")),
                            ),
                        ),
                )
            })
            .when(matches!(self.kind, Kind::Ssh(_)), |d| {
                d.when(!self.accounts.is_empty(), |d| {
                    let items = std::iter::once((None, label("ssh.access.manual")))
                        .chain(
                            self.accounts
                                .iter()
                                .enumerate()
                                .map(|(i, a)| (Some(i), format!("{} · {}", a.title, a.user))),
                        )
                        .collect();
                    d.child(row("ssh.access.choose").child(Self::select(
                        "quick-account",
                        self.account,
                        items,
                        |form, value, _, _| form.account = value,
                        cx,
                    )))
                })
                .when(self.account.is_none(), |d| {
                    d.child(
                        row("ssh.user").child(
                            div().flex_1().min_w_0().child(
                                Input::new(&self.user)
                                    .id("ssh.user")
                                    .small()
                                    .aria_label(label("ssh.user")),
                            ),
                        ),
                    )
                    .child(
                        row("ssh.access.method").child(Self::select(
                            "quick-method",
                            self.method,
                            Method::ALL
                                .into_iter()
                                .map(|m| (m, label(m.label())))
                                .collect(),
                            |form, m, _, _| form.method = m,
                            cx,
                        )),
                    )
                    .when(
                        matches!(self.method, Method::Auto | Method::Key),
                        |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Button::new("pick-quick-key")
                                            .small()
                                            .label(label("ssh.credentials.pick_key"))
                                            .on_click(move |_, win, cx| {
                                                key_picker::pick_for_input(&key, win, cx)
                                            }),
                                    )
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Input::new(&self.key)
                                                .id("quick-key")
                                                .small()
                                                .cleanable(true)
                                                .aria_label(label("ssh.keyfile")),
                                        ),
                                    ),
                            )
                        },
                    )
                })
                .when_some(self.account, |d, i| {
                    d.child(row("ssh.access.method").child(label(self.accounts[i].method.label())))
                })
                .when(self.gateway.is_some(), |d| {
                    d.child(
                        Checkbox::new("quick-jump")
                            .label(label("ssh.jump.via"))
                            .checked(self.via)
                            .on_change(cx.listener(|form, b, _, cx| {
                                form.via = *b;
                                cx.notify();
                            })),
                    )
                })
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .flex_wrap()
                        .child(
                            Checkbox::new("quick-save")
                                .label(label("ssh.quick.save"))
                                .checked(self.save)
                                .on_change(cx.listener(|form, b, _, cx| {
                                    form.save = *b;
                                    cx.notify();
                                })),
                        )
                        .when(self.split.is_none(), |d| {
                            d.child(row("server.layout.target").child(Self::select(
                                "quick-tab",
                                self.tab,
                                vec![
                                    (true, label("server.layout.tab")),
                                    (false, label("server.layout.neighbor")),
                                ],
                                |form, tab, _, _| form.tab = tab,
                                cx,
                            )))
                        }),
                )
            })
            .map(|d| {
                if let (Kind::Stream(kind), Some(fields)) = (self.kind, &self.stream) {
                    d.child(fields.render_stream_fields(kind, cx)).when(
                        matches!(kind, StreamKind::Tcp(Protocol::Raw | Protocol::Telnet)),
                        |d| {
                            d.child(
                                div()
                                    .text_color(cx.theme().danger)
                                    .child(label("ssh.quick.warning")),
                            )
                        },
                    )
                } else {
                    d
                }
            })
            .child(
                Checkbox::new("quick-startup")
                    .label(label("ssh.quick.startup"))
                    .checked(self.startup)
                    .on_change(cx.listener(|form, b, _, cx| {
                        if settings::config_file("quick-connect.json")
                            .and_then(|path| settings::write_json(&path, b))
                            .is_ok()
                        {
                            form.startup = *b;
                        } else {
                            form.error = Some("ssh.profile.write_error");
                        }
                        cx.notify();
                    })),
            )
            .when_some(self.error, |d, key| {
                d.child(div().text_color(cx.theme().danger).child(label(key)))
            })
    }
}
