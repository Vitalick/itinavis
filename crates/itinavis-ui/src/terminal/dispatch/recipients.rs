//! Recipient-specific actions sit above the same tree used by the two sidebars.
use super::*;
use crate::{
    controls::Checkbox,
    selection_tree::{self, Item as TreeItem},
};
use gpui_kit::{
    base::FocusTrapElement,
    component::{scroll::ScrollableElement, tooltip::Tooltip},
};
use itinavis_ui_components::ButtonGroup;

pub(super) fn terminal_count(count: usize) -> String {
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

    fn send_options(&self, cx: &Context<Self>) -> Div {
        let option = |id: &'static str, title: String, selected: bool| {
            Button::new(id).label(title).selected(selected).child(
                gpui_kit::component::Icon::new(IconName::Check)
                    .xsmall()
                    .when(!selected, |icon| icon.invisible()),
            )
        };
        let shortcut = |id: &'static str, title: &'static str, modified| {
            option(id, itinavis::shortcut(title), self.switch_enter == modified)
                .min_w(rems(3.))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.switch_enter = modified;
                    cx.notify();
                }))
        };
        let stagger = self.stagger_commands(cx);
        let delivery = |id: &'static str, key: &str, sequential| {
            option(id, label(key), stagger == sequential)
                .tooltip(label("command.dispatch.series_hint"))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if !s.sending() && s.stagger_commands(cx) != sequential {
                        let _ = s.owner.update(cx, |w, cx| {
                            w.settings.stagger_commands = sequential;
                            w.save_settings(cx);
                        });
                        cx.notify();
                    }
                }))
        };
        let setting = |key: &'static str, buttons: ButtonGroup| {
            let title = label(key);
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_1()
                .id(key)
                .role(Role::Group)
                .aria_label(title.clone())
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(title),
                )
                .child(buttons.small().compact())
        };
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_2()
            .child(setting(
                "command.dispatch.send_key",
                ButtonGroup::new("send-key")
                    .child(shortcut("send-enter", "Enter", false))
                    .child(shortcut("send-modified-enter", "Ctrl+Enter", true)),
            ))
            .child(setting(
                "command.dispatch.delivery",
                ButtonGroup::new("delivery")
                    .disabled(self.sending())
                    .child(delivery(
                        "send-simultaneous",
                        "command.dispatch.simultaneous",
                        false,
                    ))
                    .child(delivery("send-series", "command.dispatch.series", true)),
            ))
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

    fn toggle_pane_folder(&mut self, group: PaneId, cx: &mut Context<Self>) {
        if !self.collapsed_panes.remove(&group) {
            self.collapsed_panes.insert(group);
        }
        cx.notify();
    }

    fn set_recipient(&mut self, id: PaneId, checked: bool, cx: &mut Context<Self>) {
        self.choose(|r| if r.id == id { checked } else { r.checked }, cx);
    }

    fn recipient_tree(&self, cx: &Context<Self>) -> impl IntoElement {
        let mut list = selection_tree::list(cx)
            .max_h(rems(14.))
            .id("targets")
            .test_support()
            .role(Role::Tree)
            .aria_label(label("command.dispatch.recipients"))
            .flex()
            .flex_col()
            .overflow_y_scrollbar();
        for members in self.targets.chunk_by(|a, b| a.group == b.group) {
            let group = members[0].group;
            let Some(index) = self.pane_order.iter().position(|&id| id == group) else {
                continue;
            };
            let expanded = !self.collapsed_panes.contains(&group);
            let total = members.len();
            let checked = members.iter().filter(|r| r.checked).count();
            let heading = format!(
                "{} {} · {checked} {} {total}",
                label("command.dispatch.pane"),
                index + 1,
                label("command.dispatch.of")
            );
            let checkbox = Checkbox::new(("group", group))
                .accessibility_label(heading.clone())
                .checked(checked == total)
                .mixed(checked != 0 && checked != total)
                .on_change(cx.listener(move |s, checked: &bool, _, cx| {
                    s.choose_pane(group, *checked, cx);
                }));
            let folder = selection_tree::Branch::root()
                .item(TreeItem::Folder { expanded }, heading.clone(), cx)
                .id(("recipient-folder", group))
                .test_support()
                .role(Role::TreeItem)
                .aria_label(heading)
                .aria_expanded(expanded)
                .aria_selected(checked == total)
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .rounded_sm()
                .border_1()
                .border_color(transparent_black())
                .focus_visible(|d| d.border_color(cx.theme().ring))
                .on_click(cx.listener(move |s, _, _, cx| s.toggle_pane_folder(group, cx)))
                .on_key_down(cx.listener(move |s, event: &KeyDownEvent, _, cx| {
                    match event.keystroke.key.as_str() {
                        "space" => s.choose_pane(group, checked != total, cx),
                        "enter" => s.toggle_pane_folder(group, cx),
                        "left" if expanded => s.toggle_pane_folder(group, cx),
                        "right" if !expanded => s.toggle_pane_folder(group, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }));
            list = list.child(
                selection_tree::row(checked == total, Some(checkbox), cx)
                    .id(("recipient-pane", group))
                    .when(checked < total, |d| {
                        d.hover(|d| d.bg(cx.theme().list_hover))
                    })
                    .child(folder)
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
                    }),
            );
            if !expanded {
                continue;
            }
            let branches = selection_tree::branches(std::iter::repeat_n(1, total));
            for (target, branch) in members.iter().zip(branches) {
                let id = target.id;
                let checked = target.checked;
                let name = target.name.clone();
                let checkbox = Checkbox::new(("destination", id))
                    .accessibility_label(name.clone())
                    .checked(checked)
                    .on_change(cx.listener(move |s, checked: &bool, _, cx| {
                        s.set_recipient(id, *checked, cx)
                    }));
                list = list.child(
                    selection_tree::row(checked, Some(checkbox), cx)
                        .id(("recipient-row", id))
                        .test_support()
                        .when(!checked, |d| d.hover(|d| d.bg(cx.theme().list_hover)))
                        .child(
                            branch
                                .item(TreeItem::Terminal, name.clone(), cx)
                                .id(("recipient-terminal", id))
                                .role(Role::TreeItem)
                                .aria_label(name.clone())
                                .aria_selected(checked)
                                .test_support()
                                .cursor_pointer()
                                .tooltip(move |win, cx| Tooltip::new(name.clone()).build(win, cx))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.set_recipient(id, !checked, cx)
                                })),
                        ),
                );
            }
        }
        list
    }

    pub(super) fn recipient_list(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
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
            .child(self.recipient_tree(cx))
            .child(self.send_options(cx))
            .child(
                div()
                    .id("recipient-note")
                    .test_support()
                    .flex_none()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("command.dispatch.recipient_note")),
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
}
