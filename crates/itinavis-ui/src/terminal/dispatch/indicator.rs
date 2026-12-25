use super::*;
use gpui_kit::component::{Icon, menu::PopupMenu};

/// Keep the session identity as well as the tab number while a menu is open.
#[derive(PartialEq)]
pub(super) struct TabTerminals(BTreeMap<PaneId, (EntityId, u64)>);

impl TabTerminals {
    pub(super) fn contains(&self, r: &Recipient) -> bool {
        self.0.get(&r.id) == Some(&(r.shell.entity_id(), r.epoch))
    }
}

#[derive(Clone, Copy)]
enum TabScope {
    Pane(PaneId),
    Marked(Option<PaneId>),
}

impl Workspace {
    pub(super) fn marked_terminals(&self, cx: &App) -> Option<TabTerminals> {
        self.tab_terminals(TabScope::Marked(None), cx)
    }

    fn tab_terminals(&self, scope: TabScope, cx: &App) -> Option<TabTerminals> {
        if !self.settings.command || self.dispatch_blocked(cx) {
            return None;
        }
        let mut selected = BTreeMap::new();
        let group = match scope {
            TabScope::Pane(id) => Some(id),
            TabScope::Marked(group) => group,
        };
        for (&panel, tabs) in &self.groups {
            if group.is_some_and(|id| id != panel) {
                continue;
            }
            for &id in &tabs.tabs {
                if matches!(scope, TabScope::Marked(_)) && !tabs.marked.contains(&id) {
                    continue;
                }
                if let Some(shell) = self.command_session(id, cx) {
                    selected.insert(id, (shell.entity_id(), shell.read(cx).epoch));
                }
            }
        }
        (!selected.is_empty()).then_some(TabTerminals(selected))
    }

    pub(crate) fn pane_recipient_menu(
        &self,
        group: PaneId,
        menu: PopupMenu,
        cx: &Context<Self>,
    ) -> PopupMenu {
        self.tab_recipient_menu(TabScope::Pane(group), menu, cx)
    }

    pub(crate) fn marked_recipient_menu(
        &self,
        group: PaneId,
        menu: PopupMenu,
        cx: &Context<Self>,
    ) -> PopupMenu {
        self.tab_recipient_menu(TabScope::Marked(Some(group)), menu, cx)
    }

    fn tab_recipient_menu(
        &self,
        scope: TabScope,
        menu: PopupMenu,
        cx: &Context<Self>,
    ) -> PopupMenu {
        let selected = self.tab_terminals(scope, cx);
        if selected.is_none() && matches!(scope, TabScope::Marked(_)) {
            return menu;
        }
        let owner = cx.weak_entity();
        menu.item(
            PopupMenuItem::new(label("command.dispatch.send_here"))
                .icon(assets::IconName::Send)
                .disabled(selected.is_none() || self.sending_commands(cx))
                .on_click(move |_, win, cx| {
                    if let Some(selected) = &selected {
                        let _ = owner.update(cx, |w, cx| {
                            w.choose_tab_recipients(scope, selected, win, cx)
                        });
                    }
                }),
        )
    }

    fn choose_tab_recipients(
        &mut self,
        scope: TabScope,
        selected: &TabTerminals,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sending_commands(cx) || self.tab_terminals(scope, cx).as_ref() != Some(selected) {
            return;
        }
        if self.command_dispatch.is_none() {
            self.command_dispatch = self.create_dispatch(true, win, cx);
        }
        let Some(form) = &self.command_dispatch else {
            return;
        };
        let bar = form.read(cx);
        if bar.active != self.active || bar.input.read(cx).is_composing() {
            return;
        }
        let targets = self.recipients(bar.current, cx);
        form.update(cx, |bar, cx| {
            bar.sync_targets(targets);
            // Leave focus alone. Focusing a paused direct input field would
            // start forwarding the next keystroke.
            bar.picker = false;
            match scope {
                TabScope::Pane(group) => bar.choose_pane(group, true, cx),
                TabScope::Marked(_) => bar.choose(|r| selected.contains(r), cx),
            }
        });
        cx.notify();
    }

    pub(crate) fn recipient_indicator<T: ParentElement + Styled>(
        &self,
        tab: T,
        id: PaneId,
        compact_badge: Option<crate::tabs::TabBadge>,
        preview: bool,
        win: &Window,
        cx: &Context<Self>,
    ) -> T {
        let bar = self.command_dispatch.as_ref().map(|form| form.read(cx));
        let checked = bar.is_some_and(|s| {
            s.selected()
                .any(|r| r.id == id && r.live(self, cx).is_some())
        });
        let live = !preview && checked && bar.is_some_and(|s| s.live(win));
        let enabled = !preview
            && self.settings.command
            && !self.dispatch_blocked(cx)
            && !self.sending_commands(cx)
            && self.command_session(id, cx).is_some();
        let hint = label(if !enabled {
            "terminal.unavailable"
        } else if live {
            "command.dispatch.stop_receiving"
        } else if checked {
            "command.dispatch.remove"
        } else {
            "command.dispatch.add"
        });
        let icon = if live {
            Icon::new(assets::IconName::Keyboard).text_color(cx.theme().link)
        } else if checked {
            Icon::new(assets::IconName::Send).text_color(cx.theme().link)
        } else {
            Icon::new(assets::IconName::SquareTerminal).text_color(cx.theme().muted_foreground)
        };
        let button = Button::new(("tab-recipient", id))
            .xsmall()
            .compact()
            .ghost()
            .map(|b| match compact_badge {
                Some(badge) => b.child(
                    div()
                        .size_4()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(badge.strip_badge(id, true, cx)),
                ),
                None => b.icon(icon),
            })
            .selected(live)
            .disabled(!enabled)
            .accessibility_label(hint.clone())
            .tooltip(hint)
            .on_mouse_down(MouseButton::Left, |_, win, cx| {
                win.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |w, _, win, cx| {
                cx.stop_propagation();
                w.toggle_recipient(id, win, cx);
            }));
        // The active tab stripe lives on the outer edge. Recipients are
        // marked on the edge facing the pane, even when badges become dots.
        let tab = if checked && !preview {
            tab.child(
                div()
                    .id(("recipient-underline", id))
                    .test_support()
                    .absolute()
                    .left_2()
                    .right_2()
                    .when(self.settings.tab_bar.bottom, |d| d.top(px(1.)))
                    .when(!self.settings.tab_bar.bottom, |d| d.bottom(px(1.)))
                    .h(px(2.))
                    .rounded_full()
                    .bg(cx.theme().link),
            )
        } else {
            tab
        };
        if live {
            tab.bg(cx.theme().primary.opacity(0.24))
                .border_color(cx.theme().primary)
                .child(
                    div()
                        .id(("tab-receiving", id))
                        .test_support()
                        .flex_none()
                        .child(button),
                )
        } else if checked {
            tab.child(
                div()
                    .id(("tab-command-target", id))
                    .test_support()
                    .flex_none()
                    .child(button),
            )
        } else {
            tab.child(button)
        }
    }

    fn toggle_recipient(&mut self, id: PaneId, win: &mut Window, cx: &mut Context<Self>) {
        if self.sending_commands(cx)
            || self.dispatch_blocked(cx)
            || self.command_session(id, cx).is_none()
        {
            return;
        }
        let existing = self.command_dispatch.is_some();
        if !existing {
            self.command_dispatch = self.create_dispatch(true, win, cx);
        }
        let Some(form) = self.command_dispatch.clone() else {
            return;
        };
        let targets = self.recipients(form.read(cx).current, cx);
        form.update(cx, |bar, cx| {
            bar.sync_targets(targets);
            bar.picker = false;
            bar.choose(
                |r| {
                    if existing {
                        r.checked ^ (r.id == id)
                    } else {
                        r.id == id
                    }
                },
                cx,
            );
        });
    }
}

impl Dispatch {
    pub(super) fn choose_pane(&mut self, group: PaneId, checked: bool, cx: &mut Context<Self>) {
        self.choose(|r| if r.group == group { checked } else { r.checked }, cx);
    }

    pub(super) fn live(&self, win: &Window) -> bool {
        self.direct && !self.picker && !self.sending() && self.keys.is_focused(win)
    }
}
