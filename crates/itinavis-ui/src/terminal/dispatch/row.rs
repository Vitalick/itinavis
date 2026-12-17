use super::*;
use crate::controls::Checkbox;
use gpui_kit::component::input::Textarea;

impl Dispatch {
    pub(super) fn order_label(&self) -> String {
        label(if self.serial {
            "command.dispatch.series"
        } else {
            "command.dispatch.simultaneous"
        })
    }

    fn recipient_list(&self, cx: &Context<Self>) -> AnyElement {
        let active = self.current;
        let mut list = div()
            .id("targets")
            .max_h(rems(10.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1();
        let mut previous = None;
        for (i, t) in self.targets.iter().enumerate() {
            if previous != Some(t.group) {
                let group = t.group;
                previous = Some(group);
                let mut members = self.targets.iter().filter(|r| r.group == group);
                let all = members.clone().all(|r| r.checked);
                let some = members.any(|r| r.checked);
                list = list.child(
                    Checkbox::new(("group", group))
                        .label(format!("{} {}", label("command.dispatch.group"), group + 1))
                        .checked(all)
                        .mixed(some && !all)
                        .on_change(cx.listener(move |s, checked: &bool, _, cx| {
                            s.choose(
                                |r| {
                                    if r.group == group {
                                        *checked
                                    } else {
                                        r.checked
                                    }
                                },
                                cx,
                            );
                        })),
                );
            }
            list = list.child(
                div().pl_4().child(
                    Checkbox::new(("destination", i))
                        .label(t.name.clone())
                        .checked(t.checked)
                        .on_change(cx.listener(move |s, checked: &bool, _, cx| {
                            let id = s.targets[i].id;
                            s.choose(|r| if r.id == id { *checked } else { r.checked }, cx);
                        })),
                ),
            );
        }
        div()
            .id("command-recipients")
            .test_support()
            .flex()
            .flex_col()
            .gap_1()
            .py_1()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .items_center()
                    .child(label("command.dispatch.recipients"))
                    .child(
                        Button::new("active")
                            .small()
                            .disabled(active.is_none())
                            .label(label("command.dispatch.active"))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.choose(|r| Some(r.id) == active, cx)
                            })),
                    )
                    .child(
                        Button::new("visible")
                            .small()
                            .label(label("command.dispatch.visible"))
                            .on_click(cx.listener(|s, _, _, cx| s.choose(|r| r.visible, cx))),
                    )
                    .child(
                        Button::new("all")
                            .small()
                            .label(label("command.dispatch.all"))
                            .on_click(cx.listener(|s, _, _, cx| s.choose(|_| true, cx))),
                    )
                    .child(
                        Button::new("command-clear")
                            .small()
                            .label(label("command.dispatch.none"))
                            .on_click(cx.listener(|s, _, _, cx| s.choose(|_| false, cx))),
                    )
                    .child(
                        Checkbox::new("switch-enter")
                            .label(label("command.dispatch.switch_enter"))
                            .checked(self.switch_enter)
                            .on_change(cx.listener(|s, value, _, cx| {
                                s.switch_enter = *value;
                                cx.notify();
                            })),
                    ),
            )
            .child(list)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("command.dispatch.no_secrets")),
            )
            .into_any_element()
    }

    fn editor(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        if self.direct {
            let focused = self.keys.is_focused(win);
            let mode = label(if focused {
                "command.dispatch.direct_active"
            } else {
                "command.dispatch.direct_paused"
            });
            return div()
                .id("command-live")
                .test_support()
                .role(Role::TextInput)
                .aria_label(mode.clone())
                .tab_stop(true)
                .track_focus(&self.keys)
                .key_context(DISPATCH_CONTEXT)
                .capture_key_down(cx.listener(Self::direct_key))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, win, cx| win.focus(&s.keys, cx)),
                )
                .flex()
                .items_center()
                .h_8()
                .px_2()
                .gap_2()
                .rounded_md()
                .border_1()
                .cursor_text()
                .border_color(if focused {
                    cx.theme().ring
                } else {
                    cx.theme().input
                })
                .bg(cx.theme().background)
                .overflow_hidden()
                .child(
                    div()
                        .text_xs()
                        .truncate()
                        .max_w(relative(0.55))
                        .text_color(if focused {
                            cx.theme().link
                        } else {
                            cx.theme().muted_foreground
                        })
                        .child(mode),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .id("command-live-text")
                                .test_support()
                                .min_w_0()
                                .truncate()
                                .text_ellipsis_start()
                                .text_color(cx.theme().foreground)
                                .child(self.preview.clone()),
                        )
                        .when(focused, |d| {
                            d.child(
                                div()
                                    .id("command-caret")
                                    .test_support()
                                    .flex_none()
                                    .w(px(2.))
                                    .h_4()
                                    .bg(cx.theme().foreground),
                            )
                        }),
                )
                .into_any_element();
        }
        div()
            .id("terminal-command")
            .test_support()
            .capture_action(cx.listener(Self::prepared_key))
            .capture_key_down(cx.listener(|s, event: &KeyDownEvent, win, cx| {
                let key = &event.keystroke;
                if key.key == "escape" && key.modifiers == Modifiers::default() {
                    if s.picker {
                        s.toggle_picker(win, cx);
                    } else {
                        s.dismiss(win, cx);
                    }
                } else if key.key == "m"
                    && key.modifiers.shift
                    && !key.modifiers.alt
                    && (key.modifiers.control || key.modifiers.secondary(cx))
                {
                    s.toggle_picker(win, cx);
                } else if cx.platform_info().is_mac()
                    && key.key == "enter"
                    && key.modifiers.control
                    && !key.modifiers.platform
                    && !key.modifiers.alt
                {
                    s.prepared_key(
                        &Enter {
                            secondary: true,
                            shift: key.modifiers.shift,
                        },
                        win,
                        cx,
                    );
                } else {
                    return;
                }
                win.prevent_default();
                cx.stop_propagation();
            }))
            .child(
                Textarea::new(&self.input)
                    .small()
                    .aria_label(label("command.dispatch.submit")),
            )
            .into_any_element()
    }
}

impl Render for Dispatch {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.selected().count();
        let names = self.recipients();
        let summary = match count {
            0 => label("command.dispatch.recipients"),
            1 => names.clone(),
            _ => format!("{} · {count}", label("command.dispatch.recipients")),
        };
        let mut short = summary.chars().take(24).collect::<String>();
        if short.len() < summary.len() {
            short.push('…');
        }
        let busy = self.sending();
        let targets = format!(
            "{}  {}\n{names}",
            label("command.dispatch.recipients"),
            itinavis::shortcut("Ctrl+Shift+M")
        );
        let direct = label(if self.direct {
            "command.dispatch.line"
        } else if !self.input.read(cx).value().is_empty() {
            "command.dispatch.send_draft"
        } else {
            "command.dispatch.direct"
        });
        let title = Button::new("command-targets")
            .small()
            .ghost()
            .w_full()
            .selected(self.picker)
            .icon(assets::IconName::Users)
            .child(
                div()
                    .id("command-audience")
                    .test_support()
                    .truncate()
                    .child(short),
            )
            .accessibility_label(targets.clone())
            .tooltip(targets)
            .disabled(self.direct || busy)
            .on_click(cx.listener(|s, _, win, cx| {
                s.toggle_picker_at(Some(win.mouse_position().x), win, cx)
            }));
        let actions = div()
            .flex()
            .gap_1()
            .items_center()
            .when(count > 1, |bar| {
                bar.child(
                    Button::new("command-series")
                        .small()
                        .ghost()
                        .selected(self.serial)
                        .label(if self.serial { "1›2" } else { "1+2" })
                        .disabled(self.direct || busy)
                        .tooltip(format!(
                            "{} · {}",
                            self.order_label(),
                            label("command.dispatch.series_hint")
                        ))
                        .on_click(cx.listener(|s, _, _, cx| {
                            if s.sending() {
                                return;
                            }
                            s.serial = !s.serial;
                            cx.notify();
                        })),
                )
            })
            .when(!self.direct, |bar| {
                bar.child(commands::newline_button(&self.input))
            })
            .when(
                self.owner.upgrade().is_some_and(|w| w.read(cx).expanded),
                |bar| {
                    bar.child(
                        Button::new("commands-library-expanded")
                            .small()
                            .compact()
                            .ghost()
                            .icon(assets::IconName::BookOpen)
                            .accessibility_label(label("snippet.library"))
                            .tooltip(label("snippet.library"))
                            .on_click(cx.listener(|s, _, win, cx| {
                                let _ = s.owner.update(cx, |w, cx| w.toggle_library(win, cx));
                            })),
                    )
                },
            )
            .child(
                Button::new("direct")
                    .small()
                    .ghost()
                    .selected(self.direct)
                    .disabled(count == 0 || (busy && !self.direct))
                    .icon(assets::IconName::Keyboard)
                    .accessibility_label(direct.clone())
                    .tooltip(direct)
                    .on_click(cx.listener(|s, _, win, cx| s.toggle(win, cx))),
            )
            .when(!self.direct, |bar| {
                bar.child(
                    Button::new("command-submit")
                        .small()
                        .ghost()
                        .disabled(count == 0 || busy)
                        .icon(assets::IconName::Send)
                        .accessibility_label(label("command.dispatch.submit"))
                        .tooltip(label("command.dispatch.submit"))
                        .on_click(cx.listener(|s, _, win, cx| s.request(Intent::Line, win, cx))),
                )
            })
            .when(self.manual, |bar| {
                bar.child(
                    Button::new("command-close")
                        .small()
                        .ghost()
                        .icon(IconName::Close)
                        .disabled(busy)
                        .accessibility_label(label("common.dismiss"))
                        .tooltip(label("common.dismiss"))
                        .on_click(cx.listener(|s, _, win, cx| s.dismiss(win, cx))),
                )
            });
        let live = self.direct && self.keys.is_focused(win);
        crate::commands::command_strip(title, self.editor(win, cx), actions)
            .id("terminal-command-bar")
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, event: &MouseDownEvent, win, cx| {
                    if !s.direct && !s.sending() && !s.picker {
                        s.toggle_picker_at(Some(event.position.x), win, cx);
                    }
                }),
            )
            .when(count > 1 || live, |bar| {
                bar.bg(cx.theme().danger.opacity(0.08))
            })
            .when(self.picker && !busy, |bar| {
                let viewport = win.viewport_size();
                let rem = win.rem_size();
                let left = self
                    .owner
                    .upgrade()
                    .map_or(px(0.), |w| w.read(cx).command_left.get());
                let x = self.picker_x.unwrap_or(left + rem * 0.75);
                let align = if x > viewport.width / 2. {
                    Anchor::BottomRight
                } else {
                    Anchor::BottomLeft
                };
                bar.child(
                    div().absolute().left_0().top_0().child(deferred(
                        anchored()
                            .anchor(align)
                            .offset(point(x - left, -rem * 0.25))
                            .snap_to_window_with_margin(rem * 0.25)
                            .child(
                                div()
                                    .occlude()
                                    .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                                        if s.picker {
                                            s.picker = false;
                                            cx.notify();
                                        }
                                    }))
                                    .w((rem * 32.).min(viewport.width * 0.95))
                                    .px_3()
                                    .py_2()
                                    .rounded_lg()
                                    .shadow_lg()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .bg(cx.theme().popover)
                                    .text_color(cx.theme().popover_foreground)
                                    .child(self.recipient_list(cx))
                                    .relative()
                                    .with_animation(
                                        "recipient-menu-enter",
                                        commands::opening(),
                                        |d, t| d.top(px(5. * (1. - t))).opacity(t),
                                    ),
                            ),
                    )),
                )
            })
            .when(!self.picker && (self.error.is_some() || count > 1), |bar| {
                let status = label(if busy {
                    "command.dispatch.sending"
                } else if live {
                    "command.dispatch.armed"
                } else {
                    "command.dispatch.selected"
                });
                let text = self
                    .error
                    .clone()
                    .unwrap_or_else(|| format!("{status} · {names}"));
                bar.child(
                    div()
                        .absolute()
                        .left(px(12.))
                        .bottom(relative(1.))
                        .max_w(relative(0.9))
                        .px_2()
                        .rounded_md()
                        .bg(cx.theme().popover)
                        .text_xs()
                        .text_color(if live || self.error.is_some() {
                            cx.theme().danger
                        } else {
                            cx.theme().muted_foreground
                        })
                        .child(
                            div()
                                .id("command-error")
                                .test_support()
                                .truncate()
                                .child(text),
                        )
                        .with_animation("command-feedback-enter", commands::opening(), |d, t| {
                            d.opacity(t)
                        }),
                )
            })
    }
}
