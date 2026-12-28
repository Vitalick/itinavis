use super::*;
use gpui_kit::component::menu::PopupMenu;

fn action_item(key: &'static str) -> PopupMenuItem {
    let shortcut = match key {
        "snippet.send_active" => "Enter",
        "snippet.send_all" => "Shift+Enter",
        "snippet.edit" => "Alt+Enter",
        _ => return PopupMenuItem::new(label(key)),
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
        let menu = menu.submenu(label("snippet.send_to"), win, cx, move |menu, _, _| {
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
                |s, key, win, cx| {
                    s.choose(key.clone(), win, cx);
                    s.use_selected(SavedAction::Active, win, cx);
                },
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
        });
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
                .icon(crate::assets::IconName::Pin),
            )
        };
        let menu = menu
            .item(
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
            );
        if key.imported {
            menu
        } else {
            menu.item(action("snippet.delete", Self::delete_command))
        }
    }
}
