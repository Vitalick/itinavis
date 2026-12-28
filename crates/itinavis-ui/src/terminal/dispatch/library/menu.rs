use super::*;
use gpui_kit::component::menu::PopupMenu;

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
        let action = |title: &str, execute: CommandAction| {
            let owner = owner.clone();
            let key = key.clone();
            PopupMenuItem::new(label(title)).on_click(move |_, win, cx| {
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
