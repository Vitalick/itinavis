//! The secondary button anchors a range. Only its release opens the popup.
//! Keep the toolkit context trigger for keyboard and touch access.
use super::*;
use gpui_kit::component::menu::PopupMenu;

mod actions;
mod connections;
mod folders;
mod shortcuts;
use connections::Launch;

#[derive(Default)]
pub(in crate::remote::profiles) struct ServerContext {
    pub(in crate::remote::profiles) double_click_selection: Option<selection::DoubleClickSelection>,
    pub(super) insertion: Option<(Target, sidebar_tree::DropPosition)>,
    pub(super) pending_rename: Option<Task<()>>,
    pub(super) rename: Option<rename::Rename>,
    pub(super) find: Option<(String, find::Fields)>,
    pub(super) drag: Option<(u64, u64)>,
    pub(super) popup: Option<(Point<Pixels>, Entity<PopupMenu>, Subscription)>,
    pub(super) scroll: ScrollHandle,
    clipboard: Option<Vec<actions::Clipboard>>,
}

pub(super) fn action(
    owner: &WeakEntity<Manager>,
    key: &'static str,
    run: impl Fn(&mut Manager, &mut Window, &mut Context<Manager>) + 'static,
) -> PopupMenuItem {
    let owner = owner.clone();
    let shortcut = match key {
        "server.actions.cut" => "Ctrl+X",
        "server.actions.copy" => "Ctrl+C",
        "server.actions.paste" => "Ctrl+V",
        "server.actions.copy_path" => "Ctrl+Shift+C",
        "server.actions.duplicate" => "Ctrl+D",
        "server.actions.find" => "Ctrl+F",
        "server.actions.next" => "F3",
        "common.rename" => "F2",
        "common.refresh" => "Ctrl+F5",
        "server.actions.properties" | "ssh.prompt.edit" => "Alt+Enter",
        "server.open.ssh" => "Ctrl+Alt+T",
        "server.actions.sftp" => "Ctrl+Alt+S",
        "server.actions.transfer" => "Alt+X",
        "server.actions.window" => "Ctrl+Alt+W",
        "server.actions.group" => "Ctrl+Alt+G",
        "server.actions.shortcuts" => "Ctrl+Alt+E",
        "server.catalog.manual" => "Alt+A",
        _ => "",
    };
    let item = if shortcut.is_empty() {
        PopupMenuItem::new(label(key))
    } else {
        PopupMenuItem::element(move |_, cx| {
            div()
                .flex()
                .flex_1()
                .gap_3()
                .items_center()
                .justify_between()
                .child(label(key))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(itinavis::shortcut(shortcut)),
                )
        })
        .accessibility_label(label(key))
    };
    crate::menus::action_icon(key, item).on_click(move |_, win, cx| {
        let _ = owner.update(cx, |m, cx| run(m, win, cx));
    })
}

impl Manager {
    pub(super) fn connection_key(
        &mut self,
        e: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mods = e.keystroke.modifiers;
        if !mods.alt || mods.shift {
            return false;
        }
        let target = if self.store.read(cx).mark_count() > 0 {
            Target::Selection
        } else if let Some(target) = self.visible_target(cx) {
            target
        } else {
            return false;
        };
        let launch = match (mods.control || mods.platform, e.keystroke.key.as_str()) {
            (true, "t") => Launch::Tabs,
            (true, "s") => Launch::Sftp,
            (true, "w") => Launch::Window,
            (true, "g") => Launch::Group,
            (false, "x") => Launch::Files,
            (false, "b")
                if matches!(target, Target::Group(_))
                    || !self.store.read(cx).checked_groups.is_empty() =>
            {
                Launch::Folder
            }
            (true, "e") if Self::desktop_shortcuts_supported() => {
                self.create_shortcuts(&target, win, cx);
                return true;
            }
            _ => return false,
        };
        self.launch_selection(launch, &target, win, cx);
        true
    }

    pub(super) fn can_paste(&self) -> bool {
        self.server_context.clipboard.is_some()
    }

    pub(super) fn start_context_selection(&mut self, id: u64, cx: &mut Context<Self>) {
        self.server_context.drag = Some((id, id));
        cx.notify();
    }

    pub(super) fn extend_context_selection(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some((start, last)) = self.server_context.drag else {
            return;
        };
        if last == id {
            return;
        }
        let rows = self.visible_servers(cx);
        let Some(a) = rows.iter().position(|v| *v == start) else {
            return;
        };
        let Some(b) = rows.iter().position(|v| *v == id) else {
            return;
        };
        self.server_context.drag = Some((start, id));
        self.point_to(start, cx);
        self.store.update(cx, |s, cx| {
            s.checked = rows[a.min(b)..=a.max(b)].iter().copied().collect();
            s.checked_groups.clear();
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn open_server_menu(
        &mut self,
        position: Point<Pixels>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, id)) = self.server_context.drag.take() else {
            return;
        };
        let manager = cx.weak_entity();
        win.defer(cx, move |win, cx| {
            let focus = win.focused(cx);
            let menu = PopupMenu::build(win, cx, |menu, win, cx| {
                let menu = menu.when_some(focus.clone(), |menu, h| menu.action_context(h));
                Self::server_menu(menu, &manager, id, win, cx)
            });
            let _ = manager.update(cx, |m, cx| {
                let dismiss =
                    cx.subscribe_in(&menu, win, move |m, menu, _: &DismissEvent, win, cx| {
                        if m.server_context
                            .popup
                            .as_ref()
                            .is_some_and(|(_, open, _)| open == menu)
                        {
                            if let Some(focus) = &focus
                                && menu.focus_handle(cx).contains_focused(win, cx)
                            {
                                focus.focus(win, cx);
                            }
                            m.server_context.popup = None;
                            cx.notify();
                        }
                    });
                menu.focus_handle(cx).focus(win, cx);
                m.server_context.popup = Some((position, menu, dismiss));
                cx.notify();
            });
        });
    }

    pub(super) fn server_menu(
        mut menu: PopupMenu,
        owner: &WeakEntity<Self>,
        id: u64,
        win: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let Some(entity) = owner.upgrade() else {
            return menu;
        };
        let m = entity.read(cx);
        let store = m.store.read(cx);
        let Some(profile) = store.data.profile(id) else {
            return menu;
        };
        let busy = store.busy || store.path.is_none();
        // A context click outside the selection addresses just that profile.
        // Keep the marks and the range anchor intact, even when the menu closes.
        let unmarked = (!store.checked.contains(&id)).then_some(id);
        let target = move || unmarked.map_or(Target::Selection, Target::Profile);
        let profiles = m.launch_profiles(unmarked, store);
        let count = profiles.len();
        let single = count == 1;
        let group = profile.group.clone();
        let edit = !profile.unavailable();
        let ssh = profile.storage.is_none();
        let reorder = single && m.filter == Filter::All && store.order == TreeOrder::Manual;
        let has_appearance = profiles.iter().any(|p| {
            if p.storage.is_some() {
                return false;
            }
            let mut reset = p.prefs.clone();
            reset.clear_appearance();
            reset != p.prefs
        });
        let portable = profiles
            .iter()
            .any(|p| !matches!(p.storage, Some(Storage::Unavailable(_))));
        menu = menu
            .scrollable(true)
            .max_h(win.viewport_size().height * 0.9)
            .label(format!("{} ({count})", label("server.actions.selected")));
        if !busy {
            for (launch, key) in [
                (
                    Launch::Tabs,
                    if single {
                        "server.open.ssh"
                    } else {
                        "server.actions.tabs"
                    },
                ),
                (Launch::Sftp, "server.actions.sftp"),
                (Launch::Files, "server.actions.transfer"),
                (Launch::Both, "server.open.pair"),
                (Launch::Window, "server.actions.window"),
                (Launch::Group, "server.actions.group"),
            ] {
                if profiles
                    .iter()
                    .any(|p| launch.mode(p, &store.data).is_some())
                {
                    menu = menu.item(action(owner, key, move |m, win, cx| {
                        m.launch_selection(launch, &target(), win, cx)
                    }));
                }
            }
        }
        menu = menu.separator();
        menu = menu.item(action(
            owner,
            "server.actions.copy_path",
            move |m, _, cx| m.copy_path(unmarked, cx),
        ));
        if single && portable {
            menu = menu
                .item(
                    action(owner, "server.actions.duplicate", move |m, w, cx| {
                        m.duplicate_profile(id, w, cx)
                    })
                    .disabled(busy),
                )
                .item(
                    action(owner, "common.rename", move |m, w, cx| {
                        m.rename_row(Target::Profile(id), w, cx)
                    })
                    .disabled(busy),
                );
        }
        if edit {
            menu = menu.item(action(owner, "ssh.prompt.edit", move |m, w, cx| {
                m.open_profile(Some(id), w, cx)
            }));
            if !busy && ssh {
                menu = Self::launch_menu(menu, owner, Some(id), win, cx);
            }
        }
        if !busy {
            let nested = owner.clone();
            menu = menu.submenu_with_icon(
                Some(assets::IconName::Folders.into()),
                label("server.actions.profiles"),
                win,
                cx,
                move |menu, _, cx| {
                    let mut menu = menu
                        .item(action(&nested, "server.actions.cut", move |m, _, cx| {
                            m.copy_selection(unmarked, true, cx)
                        }))
                        .item(action(&nested, "server.actions.copy", move |m, _, cx| {
                            m.copy_selection(unmarked, false, cx)
                        }));
                    if portable {
                        menu = menu.item(action(
                            &nested,
                            "server.actions.export",
                            move |m, win, cx| m.export_selection(&target(), win, cx),
                        ));
                    }
                    if edit && Self::desktop_shortcuts_supported() {
                        menu = menu.item(action(
                            &nested,
                            "server.actions.shortcuts",
                            move |m, win, cx| m.create_shortcuts(&target(), win, cx),
                        ));
                    }
                    if reorder {
                        for (up, key) in [(true, "bookmarks.up"), (false, "bookmarks.down")] {
                            menu = menu.item(action(&nested, key, move |m, w, cx| {
                                m.reorder(id, up, w, cx)
                            }));
                        }
                    }
                    Self::creation_items(menu.separator(), &nested, &group, false, cx)
                },
            );
            if has_appearance {
                menu = menu.item(action(owner, "server.actions.reset", move |m, win, cx| {
                    m.reset_selected_appearance(unmarked, win, cx)
                }));
            }
        }
        menu = Self::tree_menu(menu, owner, win, cx);
        if !busy {
            let remove = owner.clone();
            let caption = if single {
                label("ssh.profile.remove")
            } else {
                format!("{} ({count})", label("server.edit.remove_many"))
            };
            menu = menu.separator().item(
                PopupMenuItem::new(caption)
                    .icon(assets::IconName::Trash)
                    .on_click(move |_, win, cx| {
                        let _ = remove
                            .update(cx, |m, cx| m.remove_profiles(single.then_some(id), win, cx));
                    }),
            );
        }
        menu
    }
}
