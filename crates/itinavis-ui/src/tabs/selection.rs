//! Actions are scoped to one strip, including selected tabs outside its visible page.
use super::*;
use assets::IconName as MenuIcon;

#[derive(Clone, Copy)]
enum Action {
    SelectAll,
    Clear,
    Gather,
    Move(PaneId, Placement),
    Detach,
    Reconnect,
    Pin(bool),
    Close,
    CloseOthers,
}

impl Workspace {
    pub(crate) fn bind_tab_selection(cx: &mut App) {
        // Bound file actions and text sent to the PTY don't necessarily
        // bubble to the workspace. Observe the original focus before either
        // path runs, leaving menu navigation and drag cancellation alone.
        cx.intercept_keystrokes(|event, win, cx| {
            let key = &event.keystroke;
            // Close and detach shortcuts operate on the selected set.
            let tab_action = key.key == "w" && (key.modifiers.control || key.modifiers.platform);
            if key.is_modifier_key()
                || tab_action
                || cx.has_active_drag()
                || event.context_stack.iter().any(|c| c.contains("PopupMenu"))
                || (event.context_stack.iter().any(|c| c.contains("TabStrip")) && key.key != "tab")
            {
                return;
            }
            if let Some(target) = windows::Target::for_handle(win.window_handle(), cx)
                && !win.has_active_dialog(cx)
            {
                let _ = target
                    .owner
                    .update(cx, |w, cx| w.clear_tab_marks_except(None, cx));
            }
        })
        .detach();
    }

    pub(crate) fn clear_tab_marks_except(&mut self, keep: Option<PaneId>, cx: &mut Context<Self>) {
        for (&group, tabs) in &mut self.groups {
            if Some(group) != keep && (!tabs.marked.is_empty() || tabs.anchor.is_some()) {
                tabs.set_marks(&[], tabs.active);
                cx.notify();
            }
        }
    }

    // Explicit navigation ends a selection. Focusing a tab after a drop or
    // reconnect must leave the selection intact.
    pub(super) fn select_single_tab(
        &mut self,
        id: TabId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.files.contains_key(&id) {
            return;
        }
        self.clear_tab_marks_except(None, cx);
        self.select_tab(id, win, cx);
    }

    pub(super) fn clear_tab_marks(&mut self, group: PaneId, cx: &mut Context<Self>) {
        if let Some(tabs) = self.groups.get_mut(&group) {
            tabs.set_marks(&[], tabs.active);
            cx.notify();
        }
    }

    pub(super) fn reconnect_selection(
        &mut self,
        id: TabId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.files.contains_key(&id) {
            return;
        }
        let ids = self.groups[&self.group(id)].moving(id);
        if ids.len() > 1 {
            self.reconnect_tabs(&ids, win, cx);
        } else if self.can_reconnect_tab(id, cx) {
            self.reconnect_tab(id, win, cx);
        }
    }

    pub(super) fn selection_menu(
        &self,
        group: PaneId,
        id: TabId,
        menu: PopupMenu,
        cx: &Context<Self>,
    ) -> PopupMenu {
        let tabs = &self.groups[&group];
        let ids = tabs.moving(id);
        let all = ids.len() == tabs.tabs.len();
        let item = |name: String, action: Action| {
            let owner = cx.weak_entity();
            let ids = ids.clone();
            let icon = match action {
                Action::SelectAll => MenuIcon::ListChecks,
                Action::Clear => MenuIcon::ListMinus,
                Action::Gather => MenuIcon::Combine,
                Action::Move(_, Placement::Center) => MenuIcon::PanelRightOpen,
                Action::Move(..) => MenuIcon::Columns2,
                Action::Detach => MenuIcon::AppWindow,
                Action::Reconnect => MenuIcon::RefreshCw,
                Action::Pin(true) => MenuIcon::Pin,
                Action::Pin(false) => MenuIcon::PinOff,
                Action::Close => MenuIcon::X,
                Action::CloseOthers => MenuIcon::SquareX,
            };
            PopupMenuItem::new(name)
                .icon(icon)
                .on_click(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        let Some(tabs) = w.groups.get(&group) else {
                            return;
                        };
                        if !tabs.tabs.contains(&id) || tabs.moving(id) != ids {
                            return;
                        }
                        match action {
                            Action::SelectAll => {
                                w.clear_tab_marks_except(Some(group), cx);
                                let tabs = w.groups.get_mut(&group).unwrap();
                                tabs.marked = tabs.tabs.iter().copied().collect();
                                tabs.anchor = Some(id);
                                cx.notify();
                            }
                            Action::Clear => w.clear_tab_marks(group, cx),
                            Action::Gather => {
                                w.move_tab(id, group, Some(id), Placement::Center, win, cx)
                            }
                            Action::Move(target, placement) => {
                                w.move_tab(id, target, None, placement, win, cx)
                            }
                            Action::Detach => w.new_window(Some(id), win, cx),
                            Action::Reconnect => w.reconnect_selection(id, win, cx),
                            Action::Pin(value) => {
                                for tab in &ids {
                                    w.files.get_mut(tab).unwrap().pinned = value;
                                }
                                cx.notify();
                            }
                            Action::Close => w.close_tab_selection(id, win, cx),
                            Action::CloseOthers => w.close_siblings(id, false, win, cx),
                        }
                    });
                })
        };
        let menu = menu
            .when(tabs.tabs.len() > 1, |m| {
                m.item(item(label("tabs.select_all"), Action::SelectAll).disabled(all))
            })
            .when(!tabs.marked.is_empty(), |m| {
                m.item(item(label("tabs.clear_selection"), Action::Clear))
            });
        let menu = menu.when(tabs.marked.contains(&id), |menu| {
            self.marked_recipient_menu(group, menu, cx)
        });
        if ids.len() == 1 {
            return menu;
        }
        let reconnect = ids
            .iter()
            .filter(|&&t| self.can_batch_reconnect_tab(t, cx))
            .count();
        let close = ids
            .iter()
            .filter(|&&t| self.can_close_selected(t, cx))
            .count();
        let pin = ids.iter().any(|t| !self.files[t].pinned);
        let caption = |key, count| format!("{} · {count}", label(key));
        let peer = self
            .layout
            .neighbor(group)
            .filter(|p| self.groups.contains_key(p));
        let mut menu = menu
            .separator()
            .when(reconnect > 0, |menu| {
                menu.item(item(
                    caption("tabs.reconnect_selected", reconnect),
                    Action::Reconnect,
                ))
            })
            .item(item(
                caption(
                    if pin {
                        "tabs.pin_selected"
                    } else {
                        "tabs.unpin_selected"
                    },
                    ids.len(),
                ),
                Action::Pin(pin),
            ))
            .separator()
            .when(!all, |m| {
                m.item(item(label("tabs.gather"), Action::Gather))
                    .item(item(
                        label("tabs.split_selected"),
                        Action::Move(group, Placement::Right),
                    ))
            })
            .when_some(peer, |m, peer| {
                m.item(item(
                    caption("tabs.transfer_selected", ids.len()),
                    Action::Move(peer, Placement::Center),
                ))
            })
            .item(item(caption("tabs.detach", ids.len()), Action::Detach));
        for (caption, target) in Self::other_windows(cx) {
            let owner = cx.weak_entity();
            let ids = ids.clone();
            menu = menu.item(
                PopupMenuItem::new(caption)
                    .icon(MenuIcon::Monitor)
                    .on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            if w.groups.get(&group).is_some_and(|g| g.moving(id) == ids) {
                                w.transfer_to_window(id, &target, None, win, cx);
                            }
                        });
                    }),
            );
        }
        menu.separator()
            .item(item(caption("tabs.close_selected", close), Action::Close).disabled(close == 0))
            .item(item(label("tabs.close_others"), Action::CloseOthers).disabled(all))
    }

    pub(super) fn can_close_selected(&self, id: TabId, cx: &App) -> bool {
        !self.files[&id].pinned
            && !self.locked(id, cx)
            && !self.files[&id].pane.read(cx).renaming(cx)
    }
}
