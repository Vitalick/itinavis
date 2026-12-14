use super::*;
use itinavis_ssh::PortForward;

pub(super) struct Forward {
    enabled: bool,
    remote: bool,
    dynamic: bool,
    listen: Field,
    host: Field,
    port: Field,
}

impl Forward {
    pub(super) fn load(rule: &PortForward, win: &mut Window, cx: &mut Context<Manager>) -> Self {
        let port = |p: u16| if p == 0 { String::new() } else { p.to_string() };
        let mut input = |key, value| {
            cx.new(|cx| {
                InputState::new(win, cx)
                    .placeholder(label(key))
                    .default_value(value)
            })
        };
        Self {
            enabled: rule.enabled,
            remote: rule.remote,
            dynamic: rule.dynamic,
            listen: input("forward_listen", port(rule.listen_port)),
            host: input("forward_target", rule.host.clone()),
            port: input("forward_port", port(rule.port)),
        }
    }

    pub(super) fn draft(&self, cx: &App) -> PortForward {
        PortForward {
            enabled: self.enabled,
            remote: self.remote,
            dynamic: self.dynamic,
            listen_port: text(&self.listen, cx).parse().unwrap_or_default(),
            host: if self.dynamic {
                String::new()
            } else {
                text(&self.host, cx)
            },
            port: if self.dynamic {
                0
            } else {
                text(&self.port, cx).parse().unwrap_or_default()
            },
        }
    }
}

fn direction(remote: bool, dynamic: bool) -> String {
    label(if dynamic {
        "forward_dynamic"
    } else if remote {
        "forward_remote"
    } else {
        "forward_local"
    })
}

pub(super) fn summary(rules: &[PortForward]) -> String {
    if rules.is_empty() {
        return "0".into();
    }
    rules
        .iter()
        .map(|r| {
            format!(
                "{} · {} {}{}",
                label(if r.enabled {
                    "forward_enabled"
                } else {
                    "forward_disabled"
                }),
                direction(r.remote, r.dynamic),
                r.listen_port,
                if r.dynamic {
                    String::new()
                } else {
                    format!(" → {}:{}", r.host, r.port)
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Manager {
    pub(super) fn forward_editor(
        &self,
        batch: bool,
        busy: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label("server_forwards")),
                    )
                    .child(
                        Button::new("forward-add")
                            .small()
                            .label(label("server_forward_add"))
                            .disabled(busy)
                            .on_click(cx.listener(|m, _, win, cx| {
                                let rule = PortForward {
                                    host: "127.0.0.1".into(),
                                    ..Default::default()
                                };
                                let field = Forward::load(&rule, win, cx);
                                field.listen.update(cx, |v, cx| v.focus(win, cx));
                                m.forwards.push(field);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("server_forward_hint")),
            )
            .when(batch, |d| {
                d.child(
                    Checkbox::new("change-server_forwards")
                        .label(label("server_forward_batch"))
                        .checked(self.changes.contains("server_forwards"))
                        .on_change(cx.listener(|m, on, _, cx| {
                            if *on {
                                m.changes.insert("server_forwards");
                            } else {
                                m.changes.remove("server_forwards");
                            }
                            cx.notify();
                        })),
                )
            })
            .children(self.forwards.iter().enumerate().map(|(i, f)| {
                let input = |key: &'static str, field: &Field| {
                    Input::new(field)
                        .small()
                        .id((key, i))
                        .disabled(busy)
                        .aria_label(label(key))
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_shrink_0()
                    .py_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Checkbox::new(("forward-enabled", i))
                                    .label(label("forward_enabled"))
                                    .disabled(busy)
                                    .checked(f.enabled)
                                    .on_change(cx.listener(move |m, v, _, cx| {
                                        m.forwards[i].enabled = *v;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                gpui_kit::component::button::ButtonGroup::new((
                                    "forward-direction",
                                    i,
                                ))
                                .xsmall()
                                .children(
                                    [(false, false), (true, false), (false, true)].map(
                                        |(remote, dynamic)| {
                                            Button::new((
                                                if dynamic {
                                                    "forward-dynamic"
                                                } else if remote {
                                                    "forward-remote"
                                                } else {
                                                    "forward-local"
                                                },
                                                i,
                                            ))
                                            .label(direction(remote, dynamic))
                                            .selected(f.remote == remote && f.dynamic == dynamic)
                                            .disabled(busy)
                                            .on_click(
                                                cx.listener(move |m, _, _, cx| {
                                                    m.forwards[i].remote = remote;
                                                    m.forwards[i].dynamic = dynamic;
                                                    cx.notify();
                                                }),
                                            )
                                        },
                                    ),
                                ),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new(("forward-delete", i))
                                    .xsmall()
                                    .ghost()
                                    .icon(assets::IconName::Trash)
                                    .accessibility_label(label("menu_delete"))
                                    .tooltip(label("menu_delete"))
                                    .disabled(busy)
                                    .on_click(cx.listener(move |m, _, _, cx| {
                                        m.forwards.remove(i);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(div().w(rems(7.)).child(input("forward_listen", &f.listen)))
                            .when(f.dynamic, |d| {
                                d.child(
                                    div()
                                        .flex_1()
                                        .text_xs()
                                        .child(label("forward_dynamic_hint")),
                                )
                            })
                            .when(!f.dynamic, |d| {
                                d.child("→")
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .child(input("forward_target", &f.host)),
                                    )
                                    .child(div().w(rems(8.)).child(input("forward_port", &f.port)))
                            }),
                    )
            }))
    }
}
