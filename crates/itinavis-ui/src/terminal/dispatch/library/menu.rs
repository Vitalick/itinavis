use super::*;
use gpui_kit::component::menu::PopupMenu;
use sidebar_tree::TreeOrder;

pub(super) fn order_label(order: TreeOrder) -> &'static str {
    match order {
        TreeOrder::Alphabetic => "snippet.alphabetic",
        TreeOrder::Logical => "snippet.logical",
        TreeOrder::Manual => "snippet.manual",
    }
}

fn action_item(key: &'static str) -> PopupMenuItem {
    let shortcut = match key {
        "snippet.send_active" => "Enter",
        "snippet.send_all" => "Shift+Enter",
        "snippet.edit" => "Alt+Enter",
        "snippet.new_title" => "Alt+N",
        "snippet.new_folder" => "Ctrl+Alt+F",
        "snippet.copy" => "Ctrl+C",
        "snippet.cut" => "Ctrl+X",
        "snippet.paste" => "Ctrl+V",
        "snippet.delete" => "Delete",
        "common.rename" => "F2",
        _ => return crate::menus::action_icon(key, PopupMenuItem::new(label(key))),
    };
    shortcut_item(key, shortcut).accessibility_label(label(key))
}

type CommandAction = fn(&mut Library, &CommandKey, &mut Window, &mut Context<Library>);

impl Workspace {
    pub(crate) fn pinned_command_menu(
        owner: &WeakEntity<Workspace>,
        name: &str,
        menu: PopupMenu,
        win: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let Some(view) = owner
            .upgrade()
            .and_then(|w| w.read(cx).command_library.clone())
        else {
            return menu;
        };
        let library = view.read(cx);
        if library.busy || !library.is_pinned(name) || !library.saved.contains_key(name) {
            return menu;
        }
        let key = CommandKey {
            name: name.to_owned(),
            imported: false,
        };
        Library::command_menu(&view.downgrade(), &key, menu, win, cx)
    }
}

impl Library {
    pub(super) fn order_menu(
        mut menu: PopupMenu,
        owner: &WeakEntity<Library>,
        order: TreeOrder,
    ) -> PopupMenu {
        let action = |title, choice| {
            let owner = owner.clone();
            PopupMenuItem::new(label(title)).on_click(move |_, win, cx| {
                let _ = owner.update(cx, |s, cx| s.change_order(choice, win, cx));
            })
        };
        for choice in [TreeOrder::Alphabetic, TreeOrder::Logical, TreeOrder::Manual] {
            menu = menu.item(action(order_label(choice), choice).checked(order == choice));
        }
        menu.separator().item(
            action("server.catalog.reset_order", TreeOrder::Alphabetic)
                .icon(crate::assets::IconName::RotateCcw),
        )
    }

    pub(super) fn command_menu(
        owner: &WeakEntity<Library>,
        key: &CommandKey,
        menu: PopupMenu,
        win: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let menu = menu
            .scrollable(true)
            .max_h((win.viewport_size().height - win.rem_size() * 3.).max(px(64.)));
        let pinned = owner
            .upgrade()
            .is_some_and(|s| s.read(cx).is_pinned(&key.name));
        let action = |title: &'static str, execute: CommandAction| {
            let owner = owner.clone();
            let key = key.clone();
            action_item(title).on_click(move |_, win, cx| {
                let _ = owner.update(cx, |s, cx| execute(s, &key, win, cx));
            })
        };
        let menu = if !key.name.ends_with('/') && !key.name.is_empty() {
            let workspace = owner
                .upgrade()
                .and_then(|view| view.read(cx).owner.upgrade());
            let can_insert = workspace
                .as_ref()
                .is_some_and(|w| w.read(cx).command_insert_target(cx).is_some());
            let menu = menu.item(
                action("snippet.run", |s, key, win, cx| {
                    s.choose(key.clone(), win, cx);
                    s.use_selected(SavedAction::Run, win, cx);
                })
                .disabled(
                    workspace
                        .as_ref()
                        .is_none_or(|w| w.read(cx).files.is_empty()),
                )
                .icon(crate::assets::IconName::SquarePlay),
            );
            let sessions = workspace
                .as_ref()
                .map(|w| {
                    let w = w.read(cx);
                    w.recipients(w.current_recipient(cx), cx)
                })
                .unwrap_or_default();
            let nested = owner.clone();
            let target = key.clone();
            let menu = menu.submenu_with_icon(
                Some(crate::assets::IconName::Send.into()),
                label("snippet.send_to"),
                win,
                cx,
                move |menu, _, _| {
                    let send = |title: &'static str, action: CommandAction, enabled: bool| {
                        let owner = nested.clone();
                        let key = target.clone();
                        action_item(title)
                            .disabled(!enabled)
                            .on_click(move |_, win, cx| {
                                let _ = owner.update(cx, |s, cx| action(s, &key, win, cx));
                            })
                    };
                    menu.item(send(
                        "snippet.send_active",
                        Self::send_active,
                        sessions.iter().any(|r| r.checked),
                    ))
                    .item(send(
                        "snippet.send_all",
                        |s, key, win, cx| {
                            s.choose(key.clone(), win, cx);
                            s.use_selected(SavedAction::All, win, cx);
                        },
                        !sessions.is_empty(),
                    ))
                    .item(send(
                        "snippet.send_groups",
                        Self::choose_command_groups,
                        !sessions.is_empty(),
                    ))
                    .item(send(
                        "snippet.send_visible",
                        |s, key, win, cx| {
                            s.choose(key.clone(), win, cx);
                            s.use_selected(SavedAction::Visible, win, cx);
                        },
                        sessions.iter().any(|r| r.visible),
                    ))
                },
            );
            let menu = if key.imported {
                menu
            } else {
                menu.item(
                    action(
                        if pinned {
                            "snippet.unpin_toolbar"
                        } else {
                            "snippet.pin_toolbar"
                        },
                        |s, key, _, cx| s.toggle_pinned(&key.name, cx),
                    )
                    .icon(if pinned {
                        crate::assets::IconName::PinOff
                    } else {
                        crate::assets::IconName::Pin
                    }),
                )
            };
            menu.item(
                action("snippet.insert", |s, key, win, cx| {
                    s.choose(key.clone(), win, cx);
                    s.use_selected(SavedAction::Insert, win, cx);
                })
                .disabled(!can_insert),
            )
            .separator()
            .item(
                action("snippet.edit", |s, key, win, cx| {
                    s.edit_command(Some(key.clone()), win, cx)
                })
                .icon(crate::assets::IconName::Pencil),
            )
        } else {
            menu
        };
        if key.imported {
            return menu;
        }
        let Some(view) = owner.upgrade() else {
            return menu;
        };
        let library = view.read(cx);
        let clipboard = library.clipboard.is_some();
        let order = library.saved.tree.order;
        let mut menu = menu;
        if !key.name.is_empty() {
            menu = menu
                .item(action("common.rename", Self::rename_row))
                .item(action("snippet.delete", Self::delete_command));
        }
        if !key.name.is_empty() || !library.marked.is_empty() {
            menu = menu
                .separator()
                .item(action("snippet.cut", |s, k, _, cx| {
                    s.copy_rows(k, true, cx)
                }))
                .item(action("snippet.copy", |s, k, _, cx| {
                    s.copy_rows(k, false, cx)
                }));
        }
        let ordering = owner.clone();
        menu.item(
            action("snippet.paste", |s, k, win, cx| {
                s.paste_rows(k.folder(), win, cx)
            })
            .disabled(!clipboard),
        )
        .when(!key.folder().is_empty() && clipboard, |m| {
            m.item(action("snippet.paste_root", |s, _, win, cx| {
                s.paste_rows("", win, cx)
            }))
        })
        .separator()
        .item(action("snippet.new_title", Self::new_command).icon(crate::assets::IconName::Plus))
        .item(
            action("snippet.new_folder", Self::new_folder)
                .icon(crate::assets::IconName::FolderPlus),
        )
        .separator()
        .item(action("snippet.expand_all", |s, _, _, cx| {
            s.expand_all(true, cx)
        }))
        .item(action("snippet.collapse_all", |s, _, _, cx| {
            s.expand_all(false, cx)
        }))
        .submenu_with_icon(
            Some(crate::assets::IconName::ListOrdered.into()),
            label("snippet.order"),
            win,
            cx,
            move |menu, _, _| Self::order_menu(menu, &ordering, order),
        )
    }
}
