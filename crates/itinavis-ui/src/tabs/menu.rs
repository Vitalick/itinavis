//! Context actions shared by tab titles, compact headers and the overflow menu.
use super::*;
use assets::IconName as MenuIcon;
use gpui_kit::component::Icon;
use itinavis_plugins::{Plugin, enabled};

struct TabMenu {
    owner: WeakEntity<Workspace>,
    id: TabId,
}

impl TabMenu {
    fn item(
        &self,
        key: &str,
        icon: MenuIcon,
        action: fn(&mut Workspace, TabId, &mut Window, &mut Context<Workspace>),
    ) -> PopupMenuItem {
        let owner = self.owner.clone();
        let id = self.id;
        PopupMenuItem::new(label(key))
            .icon(icon)
            .on_click(move |_, win, cx| {
                let _ = owner.update(cx, |w, cx| {
                    if w.files.contains_key(&id) {
                        action(w, id, win, cx);
                    }
                });
            })
    }

    fn open(&self, mut menu: PopupMenu, cx: &App) -> PopupMenu {
        let Some(owner) = self.owner.upgrade() else {
            return menu;
        };
        let w = owner.read(cx);
        let Some(slot) = w.files.get(&self.id) else {
            return menu;
        };
        if enabled(Plugin::Files) {
            menu = menu.item(
                self.item("tabs.local", MenuIcon::FolderOpen, |w, id, win, cx| {
                    w.create_tab(id, Some(w.local.clone()), win, cx);
                    w.update_pane(cx, |p, cx| p.edit_path(win, cx));
                }),
            );
        }
        if enabled(Plugin::LocalTerminal) {
            menu = menu.item(self.item(
                "terminal.local.terminal",
                MenuIcon::SquareTerminal,
                |w, id, win, cx| w.local_terminal_dialog(id, win, cx),
            ));
        }
        if menus::Item::Session.available() {
            menu = menu.item(
                self.item("tabs.connect", MenuIcon::Server, |w, id, win, cx| {
                    w.connect_at(Some(id), win, cx)
                })
                .disabled(w.connecting),
            );
        }
        if menus::Item::Stream.available() {
            menu = menu.item(
                self.item("stream.session", MenuIcon::Network, |w, id, win, cx| {
                    w.stream_dialog(id, win, cx)
                }),
            );
        }
        if let Some(session) = slot.session.as_ref().filter(|s| s.has_ssh_transport()) {
            menu = menu.separator();
            if session.has_terminal() {
                menu = menu.item(self.item(
                    "server.open.new_terminal",
                    MenuIcon::SquareTerminal,
                    |w, id, win, cx| w.open_terminal(id, win, cx),
                ));
            }
            if slot.terminal_tab && enabled(Plugin::Sftp) {
                menu = menu.item(self.item(
                    "server.layout.files",
                    MenuIcon::Folder,
                    |w, id, win, cx| w.focus_files(id, win, cx),
                ));
            } else if !slot.terminal_tab && enabled(Plugin::Sftp) && !slot.direct_root() {
                let key = if slot.is_elevated(cx) {
                    "sudo.files_off"
                } else {
                    "sudo.files_open"
                };
                menu = menu.item(self.item(key, MenuIcon::Shield, Workspace::toggle_sudo));
            }
        }
        menu
    }
}

impl Workspace {
    pub(super) fn pane_context_menu(
        &self,
        group: PaneId,
        menu: PopupMenu,
        cx: &Context<Self>,
    ) -> PopupMenu {
        let owner = cx.weak_entity();
        self.pane_recipient_menu(group, menu, cx).separator().item(
            PopupMenuItem::new(label("pane.close"))
                .icon(MenuIcon::SquareX)
                .on_click(move |_, win, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        if w.groups.contains_key(&group) {
                            w.request_close_group(group, win, cx);
                        }
                    });
                }),
        )
    }

    pub(super) fn tab_actions(
        owner: &Entity<Self>,
        id: TabId,
        menu: PopupMenu,
        win: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let w = owner.read(cx);
        let Some(slot) = w.files.get(&id) else {
            return menu;
        };
        let group = w.group(id);
        let tabs = &w.groups[&group];
        if tabs.marked.len() > 1 && tabs.marked.contains(&id) {
            return owner.update(cx, |w, cx| w.selection_menu(group, id, menu, cx));
        }
        let peer = w
            .layout
            .neighbor(group)
            .filter(|p| w.groups.contains_key(p));
        let tab = TabMenu {
            owner: owner.downgrade(),
            id,
        };
        let mut menu = menu
            .item(
                tab.item("tabs.title", MenuIcon::Pencil, |w, id, win, cx| {
                    w.title_dialog(id, win, cx)
                })
                .disabled(slot.attempt.is_some()),
            )
            .when(
                !slot.pane.read(cx).is_activity() && (slot.terminal_tab || enabled(Plugin::Files)),
                |menu| {
                    menu.item(
                        tab.item("tabs.duplicate", MenuIcon::Copy, |w, id, win, cx| {
                            w.create_tab(id, None, win, cx)
                        }),
                    )
                },
            )
            .item(
                tab.item("tabs.pin", MenuIcon::Pin, |w, id, _, cx| {
                    let tab = w.files.get_mut(&id).unwrap();
                    tab.pinned = !tab.pinned;
                    cx.notify();
                })
                .checked(slot.pinned),
            );
        if enabled(Plugin::Files) && !slot.terminal_tab && !slot.pane.read(cx).is_activity() {
            menu = menu.item(
                tab.item("tabs.lock", MenuIcon::FolderLock, |w, id, _, cx| {
                    w.files[&id]
                        .pane
                        .update(cx, |p, cx| p.set_path_locked(!p.path_locked(), cx));
                })
                .checked(slot.pane.read(cx).path_locked()),
            );
        }
        if w.can_reconnect_tab(id, cx) {
            menu = menu.item(tab.item(
                "tabs.status.reconnect",
                MenuIcon::RefreshCw,
                Self::reconnect_tab,
            ));
        }
        if slot.shell.is_some() {
            let (key, icon) = if w.locked(id, cx) {
                ("terminal.lock.unlock", MenuIcon::LockOpen)
            } else {
                ("terminal.lock.action", MenuIcon::Lock)
            };
            menu = menu.item(tab.item(key, icon, |w, id, win, cx| {
                w.lock_dialog(id, false, win, cx)
            }));
        }
        if w.can_cd_here(id, cx) {
            menu = menu.item(tab.item(
                "terminal.directory.cd_here_hint",
                MenuIcon::Terminal,
                Self::cd_here,
            ));
        }
        let has_open = enabled(Plugin::Files)
            || enabled(Plugin::LocalTerminal)
            || menus::Item::Session.available()
            || menus::Item::Stream.available()
            || slot.session.as_ref().is_some_and(|s| s.has_ssh_transport());
        let close = tab
            .item("tabs.close", MenuIcon::X, |w, id, win, cx| {
                w.close_tab_selection(id, win, cx)
            })
            .disabled(slot.pinned || w.locked(id, cx));
        let several = tabs.tabs.len() > 1;
        let last = tabs.tabs.last() == Some(&id);
        let reopen = !w.closed.is_empty();
        let show_selection = several || !tabs.marked.is_empty();
        menu = menu.separator();
        if has_open {
            let open = TabMenu {
                owner: owner.downgrade(),
                id,
            };
            menu = menu.submenu_with_icon(
                Some(Icon::new(MenuIcon::FolderOpen)),
                label("tabs.open_menu"),
                win,
                cx,
                move |menu, _, cx| open.open(menu, cx),
            );
        }
        let windows = owner.update(cx, |_, cx| Self::other_windows(cx));
        let moving = TabMenu {
            owner: owner.downgrade(),
            id,
        };
        menu = menu.submenu_with_icon(
            Some(Icon::new(MenuIcon::Move)),
            label("tabs.move_menu"),
            win,
            cx,
            move |mut menu, _, _| {
                menu = menu.item(moving.item(
                    "tabs.detach",
                    MenuIcon::AppWindow,
                    |w, id, win, cx| w.new_window(Some(id), win, cx),
                ));
                if let Some(target) = peer {
                    let owner = moving.owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label("tabs.transfer"))
                            .icon(MenuIcon::PanelRightOpen)
                            .on_click(move |_, win, cx| {
                                let _ = owner.update(cx, |w, cx| {
                                    w.move_tab(id, target, None, Placement::Center, win, cx)
                                });
                            }),
                    );
                }
                for (name, target) in &windows {
                    let owner = moving.owner.clone();
                    let target = target.clone();
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .icon(MenuIcon::Monitor)
                            .on_click(move |_, win, cx| {
                                let _ = owner.update(cx, |w, cx| {
                                    w.transfer_to_window(id, &target, None, win, cx)
                                });
                            }),
                    );
                }
                menu
            },
        );
        if let Some(target) = peer {
            let owner = owner.downgrade();
            menu = menu.submenu_with_icon(
                Some(Icon::new(MenuIcon::Columns2)),
                label("tabs.arrange_menu"),
                win,
                cx,
                move |mut menu, _, _| {
                    for (key, icon, place) in [
                        ("pane.swap", MenuIcon::ArrowLeftRight, Placement::Center),
                        ("pane.left", MenuIcon::ArrowLeft, Placement::Left),
                        ("pane.right", MenuIcon::ArrowRight, Placement::Right),
                        ("pane.above", MenuIcon::ArrowUp, Placement::Above),
                        ("pane.below", MenuIcon::ArrowDown, Placement::Below),
                    ] {
                        let owner = owner.clone();
                        menu = menu.item(PopupMenuItem::new(label(key)).icon(icon).on_click(
                            move |_, _, cx| {
                                let _ = owner
                                    .update(cx, |w, cx| w.dock_group(group, target, place, cx));
                            },
                        ));
                    }
                    menu
                },
            );
        }
        if show_selection {
            menu = owner.update(cx, |w, cx| {
                w.selection_menu(group, id, menu.separator(), cx)
            });
        }
        menu.separator()
            .item(close)
            .when(several, |menu| {
                menu.item(
                    tab.item("tabs.close_others", MenuIcon::SquareX, |w, id, win, cx| {
                        w.close_siblings(id, false, win, cx)
                    }),
                )
                .item(
                    tab.item(
                        "tabs.close_right",
                        MenuIcon::PanelRightClose,
                        |w, id, win, cx| w.close_siblings(id, true, win, cx),
                    )
                    .disabled(last),
                )
            })
            .when(enabled(Plugin::Files), |menu| {
                menu.item(
                    tab.item("tabs.reopen", MenuIcon::Undo2, |w, _, win, cx| {
                        w.reopen_tab(win, cx)
                    })
                    .disabled(!reopen),
                )
            })
    }
}
