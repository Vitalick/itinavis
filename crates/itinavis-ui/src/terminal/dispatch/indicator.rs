use super::*;
use gpui_kit::component::{Icon, menu::PopupMenu};

/// Keep the session identity as well as the tab number while a menu is open.
#[derive(PartialEq)]
struct TabTerminals(BTreeMap<PaneId, (EntityId, u64)>);

impl TabTerminals {
    fn contains(&self, r: &Recipient) -> bool {
        self.0.get(&r.id) == Some(&(r.shell.entity_id(), r.epoch))
    }
}

#[derive(Clone, Copy)]
enum TabScope {
    Pane(PaneId),
    Marked(PaneId),
}

impl Workspace {
    fn tab_terminals(&self, scope: TabScope, cx: &App) -> Option<TabTerminals> {
        if !self.settings.command || self.dispatch_blocked(cx) {
            return None;
        }
        let mut selected = BTreeMap::new();
        let (TabScope::Pane(group) | TabScope::Marked(group)) = scope;
        let tabs = self.groups.get(&group)?;
        for &id in &tabs.tabs {
            if matches!(scope, TabScope::Marked(_)) && !tabs.marked.contains(&id) {
                continue;
            }
            if let Some(shell) = self.command_session(id, cx) {
                selected.insert(id, (shell.entity_id(), shell.read(cx).epoch));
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
        self.tab_recipient_menu(TabScope::Marked(group), menu, cx)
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
            bar.manual |= !self.files[&self.active].terminal_tab;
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

    pub(crate) fn is_command_recipient(&self, id: PaneId, cx: &App) -> bool {
        self.command_dispatch.as_ref().is_some_and(|form| {
            form.read(cx)
                .selected()
                .any(|r| r.id == id && r.live(self, cx).is_some())
        })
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
        let checked = self.is_command_recipient(id, cx);
        let live = !preview && checked && bar.is_some_and(|s| s.live(win));
        let indicator = div()
            .id((
                if live {
                    "tab-receiving"
                } else if checked {
                    "tab-command-target"
                } else {
                    "tab-terminal-icon"
                },
                id,
            ))
            .test_support()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size_4()
            .when(checked, |d| {
                d.aria_label(label(if live {
                    "command.dispatch.receiving"
                } else {
                    "command.dispatch.recipient"
                }))
            });
        let indicator = if let Some(badge) = compact_badge {
            indicator.child(badge.strip_badge(id, true, cx))
        } else {
            let icon = if live {
                Icon::new(assets::IconName::Keyboard).text_color(cx.theme().link)
            } else if checked {
                Icon::new(assets::IconName::Send).text_color(cx.theme().link)
            } else {
                Icon::new(assets::IconName::SquareTerminal).text_color(cx.theme().muted_foreground)
            };
            indicator.child(icon.small())
        };
        let tab = if live {
            tab.bg(cx.theme().primary.opacity(0.24))
                .border_color(cx.theme().primary)
        } else {
            tab
        };
        tab.child(indicator)
    }
}

impl Dispatch {
    pub(super) fn choose_pane(&mut self, group: PaneId, checked: bool, cx: &mut Context<Self>) {
        self.set_recipients(|r| r.group == group, checked, cx);
    }

    pub(super) fn live(&self, win: &Window) -> bool {
        self.direct && !self.picker && !self.sending() && self.keys.is_focused(win)
    }
}
