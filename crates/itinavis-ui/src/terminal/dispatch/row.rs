use super::*;
use crate::controls::Checkbox;
use gpui_kit::{
    base::FocusTrapElement,
    component::{Icon, input::Textarea, scroll::ScrollableElement},
};
use itinavis_ui_components::ButtonGroup;

fn terminal_count(count: usize) -> String {
    crate::controls::count_label(
        count as u64,
        [
            "command.dispatch.terminal_one",
            "command.dispatch.terminal_few",
            "command.dispatch.terminal_many",
        ],
    )
}

impl Dispatch {
    fn pane_color(&self, group: PaneId, cx: &App) -> Option<u32> {
        let w = self.owner.upgrade()?.read(cx);
        let slot = w.files.get(&w.groups.get(&group)?.active)?;
        if let Some(shell) = &slot.shell {
            shell.read(cx).appearance.colors.background
        } else {
            let columns = slot.pane.read(cx).columns();
            if cx.theme().is_dark() {
                columns.dark.background
            } else {
                columns.light.background
            }
        }
    }

    fn direct_button(&self, id: &'static str, win: &Window, cx: &Context<Self>) -> Button {
        let title = label(if !self.direct {
            "command.dispatch.direct_off"
        } else if self.live(win) {
            "command.dispatch.direct_on"
        } else {
            "command.dispatch.direct_wait"
        });
        let mut hint = label("command.dispatch.direct_hint");
        if !self.direct && !self.input.read(cx).value().is_empty() {
            hint = format!("{}\n{hint}", label("command.dispatch.send_draft"));
        }
        Button::new(id)
            .small()
            .ghost()
            .selected(self.direct)
            .disabled(self.sending() || (!self.direct && self.selected().next().is_none()))
            .label(title)
            .tooltip(hint)
            .on_click(cx.listener(|s, _, win, cx| {
                s.picker = false;
                s.toggle(win, cx);
            }))
    }

    fn delivery_button(&self, id: &'static str, cx: &Context<Self>) -> Button {
        Button::new(id)
            .small()
            .ghost()
            .selected(self.serial)
            .label(self.order_label())
            .disabled(self.sending())
            .tooltip(label("command.dispatch.series_hint"))
            .on_click(cx.listener(|s, _, win, cx| {
                if !s.sending() {
                    s.serial = !s.serial;
                    s.focus(win, cx);
                    cx.notify();
                }
            }))
    }

    pub(super) fn order_label(&self) -> String {
        label(if self.serial {
            "command.dispatch.series"
        } else {
            "command.dispatch.simultaneous"
        })
    }

    fn recipient_actions(&self, win: &Window, cx: &Context<Self>) -> ButtonGroup {
        use assets::IconName as Icon;
        let owner = self.owner.upgrade();
        let active = owner
            .as_ref()
            .and_then(|w| w.read(cx).current_recipient(cx));
        let marked = owner.as_ref().and_then(|w| w.read(cx).marked_terminals(cx));
        let show_labels = win.viewport_size().width > win.rem_size() * 27.;
        let action = |id: &'static str, key: &str, icon: Icon| {
            let title = label(key);
            Button::new(id)
                .icon(icon)
                .accessibility_label(title.clone())
                .tooltip(title)
        };
        ButtonGroup::new("recipient-actions")
            .small()
            .compact()
            .child(
                action("active", "command.dispatch.active", Icon::MonitorDot)
                    .when(show_labels, |b| b.label(label("command.dispatch.active")))
                    .disabled(active.is_none())
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.choose(|r| Some(r.id) == active, cx)),
                    ),
            )
            .child(
                action(
                    "marked-recipients",
                    "command.dispatch.marked",
                    Icon::ListChecks,
                )
                .when(show_labels, |b| b.label(label("command.dispatch.marked")))
                .disabled(marked.is_none())
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(marked) = &marked {
                        s.choose(|r| marked.contains(r), cx)
                    }
                })),
            )
            .child(
                action("visible", "command.dispatch.visible", Icon::Eye)
                    .on_click(cx.listener(|s, _, _, cx| s.choose(|r| r.visible, cx))),
            )
            .child(
                action("all", "command.dispatch.all", Icon::CheckCheck)
                    .on_click(cx.listener(|s, _, _, cx| s.choose(|_| true, cx))),
            )
            .child(
                action("command-clear", "command.dispatch.none", Icon::Eraser)
                    .on_click(cx.listener(|s, _, _, cx| s.choose(|_| false, cx))),
            )
    }

    fn recipient_list(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        let mut list = div()
            .min_h_0()
            .max_h(rems(14.))
            .overflow_y_scrollbar()
            .id("targets")
            .flex()
            .flex_col()
            .gap_2()
            .pr_2();
        for members in self.targets.chunk_by(|a, b| a.group == b.group) {
            let group = members[0].group;
            let Some(index) = self.pane_order.iter().position(|&id| id == group) else {
                continue;
            };
            let number = index + 1;
            let total = members.len();
            let checked = members.iter().filter(|r| r.checked).count();
            let heading = format!(
                "{} {number} · {checked} {} {total}",
                label("command.dispatch.pane"),
                label("command.dispatch.of")
            );
            let header = div()
                .flex()
                .items_center()
                .gap_2()
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    Checkbox::new(("group", group))
                        .list_row()
                        .label(heading)
                        .checked(checked == total)
                        .mixed(checked != 0 && checked != total)
                        .on_change(cx.listener(move |s, checked: &bool, _, cx| {
                            s.choose_pane(group, *checked, cx);
                        })),
                )
                .when_some(self.pane_color(group, cx), |d, color| {
                    d.child(
                        div()
                            .flex_none()
                            .size_3()
                            .rounded_sm()
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(rgb(color)),
                    )
                });
            list = list.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(header)
                    .children(members.iter().map(|t| {
                        let id = t.id;
                        div().pl_4().min_w_0().child(
                            Checkbox::new(("destination", id))
                                .list_row()
                                .label(t.name.clone())
                                .checked(t.checked)
                                .on_change(cx.listener(move |s, checked: &bool, _, cx| {
                                    s.choose(|r| if r.id == id { *checked } else { r.checked }, cx);
                                })),
                        )
                    })),
            );
        }
        let count = terminal_count(self.selected().count());
        div()
            .id("command-recipients")
            .test_support()
            .flex()
            .flex_col()
            .gap_2()
            .max_h(win.viewport_size().height * 0.72)
            .child(
                div()
                    .id("selected-recipients")
                    .test_support()
                    .role(Role::Status)
                    .aria_label(count.clone())
                    .flex_none()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(count),
            )
            .child(self.recipient_actions(win, cx).flex_none())
            .child(list)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_1()
                    .gap_1()
                    .child(
                        Checkbox::new("switch-enter")
                            .label(label("command.dispatch.switch_enter"))
                            .checked(self.switch_enter)
                            .on_change(cx.listener(|s, value, _, cx| {
                                s.switch_enter = *value;
                                cx.notify();
                            })),
                    )
                    .child(self.delivery_button("picker-delivery", cx)),
            )
            .child(
                div()
                    .id("recipient-warning")
                    .test_support()
                    .flex_none()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("command.dispatch.no_secrets")),
            )
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, win, cx| {
                let key = &e.keystroke;
                if key.key == "escape"
                    || (key.key == "m"
                        && key.modifiers.shift
                        && !key.modifiers.alt
                        && (key.modifiers.control || key.modifiers.secondary(cx)))
                {
                    win.prevent_default();
                    cx.stop_propagation();
                    s.toggle_picker(win, cx);
                }
            }))
            .focus_trap("command-recipients", &self.picker_focus)
            .into_any_element()
    }

    fn editor(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        if self.direct {
            let focused = self.live(win);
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
                })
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
        let recipients = label("command.dispatch.recipients");
        let summary = match count {
            0 => recipients,
            1 => format!("{recipients} · {names}"),
            _ => format!("{recipients} · {}", terminal_count(count)),
        };
        let busy = self.sending();
        let targets = format!(
            "{}  {}\n{names}",
            label("command.dispatch.recipients"),
            itinavis::shortcut("Ctrl+Shift+M")
        );
        let title = Button::new("command-targets")
            .small()
            .ghost()
            .max_w(rems(18.))
            .min_w_0()
            .selected(self.picker)
            .child(
                div()
                    .id("command-audience")
                    .test_support()
                    .min_w_0()
                    .truncate()
                    .child(summary),
            )
            .child(Icon::new(IconName::ChevronDown).xsmall())
            .accessibility_label(targets.clone())
            .tooltip(targets)
            .disabled(busy)
            .on_click(cx.listener(|s, _, win, cx| {
                s.toggle_picker_at(Some(win.mouse_position().x), win, cx)
            }));
        let actions = div()
            .flex()
            .gap_1()
            .items_center()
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
                            .icon(assets::IconName::SquarePlay)
                            .accessibility_label(label("snippet.library"))
                            .tooltip(label("snippet.library"))
                            .on_click(cx.listener(|s, _, win, cx| {
                                let _ = s.owner.update(cx, |w, cx| w.toggle_library(win, cx));
                            })),
                    )
                },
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
        let live = self.live(win);
        let editor = div()
            .flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .items_center()
            .child(
                div()
                    .id("command-input-slot")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(self.editor(win, cx)),
            )
            .child(actions.flex_none());
        let recipient_button = std::rc::Rc::new(std::cell::Cell::new(None));
        let controls = div()
            .when(self.picker, |bar| {
                let trigger = recipient_button.clone();
                bar.on_children_prepainted(move |buttons, _, _| {
                    trigger.set(buttons.first().copied())
                })
            })
            .flex()
            .flex_wrap()
            .min_w_0()
            .max_w_full()
            .items_center()
            .gap_1()
            .child(title)
            .child(self.direct_button("direct", win, cx))
            .child(self.delivery_button("command-series", cx));
        div()
            .relative()
            .flex()
            .flex_wrap()
            .items_center()
            .min_h(rems(2.5))
            .py_1()
            .px_3()
            .min_w_0()
            .gap_1()
            .text_sm()
            .child(controls)
            .child(editor.flex_basis(rems(17.)))
            .id("terminal-command-bar")
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, event: &MouseDownEvent, win, cx| {
                    if !s.sending() && !s.picker {
                        s.toggle_picker_at(Some(event.position.x), win, cx);
                    }
                }),
            )
            .when(live, |bar| bar.bg(cx.theme().primary.opacity(0.1)))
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
                                    .on_mouse_down_out(cx.listener(
                                        move |s, event: &MouseDownEvent, _, cx| {
                                            // The trigger toggles the list on click. Closing it
                                            // here on press would open it again on release.
                                            let trigger = recipient_button
                                                .get()
                                                .is_some_and(|b| b.contains(&event.position));
                                            if s.picker
                                                && !(event.button == MouseButton::Left && trigger)
                                            {
                                                s.picker = false;
                                                cx.notify();
                                            }
                                        },
                                    ))
                                    .w((rem * 32.).min(viewport.width * 0.95))
                                    .px_3()
                                    .py_2()
                                    .rounded_lg()
                                    .shadow_lg()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .bg(cx.theme().popover)
                                    .text_color(cx.theme().popover_foreground)
                                    .child(self.recipient_list(win, cx))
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
                        .text_color(if self.error.is_some() {
                            cx.theme().danger
                        } else if live {
                            cx.theme().link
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
