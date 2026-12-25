//! The secondary button anchors a range. Only its release opens the popup.
//! Keep the toolkit context trigger for keyboard and touch access.
use super::*;
use gpui_kit::component::menu::PopupMenu;

mod actions;
mod connections;
mod shortcuts;
use connections::Launch;

#[derive(Default)]
pub(in crate::remote::profiles) struct ServerContext {
    pub(super) drag: Option<(u64, u64)>,
    pub(super) popup: Option<(Point<Pixels>, Entity<PopupMenu>, Subscription)>,
    pub(super) scroll: ScrollHandle,
    clipboard: Option<actions::Clipboard>,
}

fn action(
    owner: &WeakEntity<Manager>,
    key: &'static str,
    run: impl Fn(&mut Manager, &mut Window, &mut Context<Manager>) + 'static,
) -> PopupMenuItem {
    let owner = owner.clone();
    PopupMenuItem::new(label(key)).on_click(move |_, win, cx| {
        let _ = owner.update(cx, |m, cx| run(m, win, cx));
    })
}

impl Manager {
    fn select_context_target(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.store.read(cx).checked.contains(&id) {
            self.store.update(cx, |store, cx| {
                store.checked = [id].into();
                store.checked_groups.clear();
                cx.notify();
            });
        }
        self.point_to(id, cx);
        cx.notify();
    }

    pub(super) fn start_context_selection(&mut self, id: u64, cx: &mut Context<Self>) {
        self.select_context_target(id, cx);
        self.server_context.drag = Some((id, id));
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
        if !entity.read(cx).store.read(cx).checked.contains(&id) {
            entity.update(cx, |m, cx| m.select_context_target(id, cx));
        }
        let m = entity.read(cx);
        let store = m.store.read(cx);
        let Some(profile) = store.data.profile(id) else {
            return menu;
        };
        let busy = store.busy || store.path.is_none();
        let count = store.checked.len();
        let single = count == 1;
        let profiles = m.launch_profiles(None, store);
        let group = profile.group.clone();
        let edit = !profile.unavailable();
        let ssh = profile.storage.is_none();
        let reorder = single && m.filter == Filter::All && !store.alphabetic;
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
        menu = menu.label(format!("{} ({count})", label("server.actions.selected")));
        if !busy {
            for (launch, key) in [
                (Launch::Tabs, "server.actions.tabs"),
                (Launch::Sftp, "server.actions.sftp"),
                (Launch::Window, "server.actions.window"),
                (Launch::Group, "server.actions.group"),
            ] {
                if profiles
                    .iter()
                    .any(|p| launch.mode(p, &store.data).is_some())
                {
                    menu = menu.item(action(owner, key, move |m, win, cx| {
                        m.launch_selection(launch, win, cx)
                    }));
                }
            }
        }
        menu = menu.separator();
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
            menu = menu.submenu(
                label("server.actions.profiles"),
                win,
                cx,
                move |menu, _, cx| {
                    let mut menu = menu
                        .item(action(&nested, "server.actions.cut", |m, _, cx| {
                            m.copy_selection(true, cx)
                        }))
                        .item(action(&nested, "server.actions.copy", |m, _, cx| {
                            m.copy_selection(false, cx)
                        }));
                    if portable {
                        menu = menu.item(action(
                            &nested,
                            "server.actions.export",
                            Self::export_selection,
                        ));
                    }
                    if edit && Self::desktop_shortcuts_supported() {
                        menu = menu.item(action(
                            &nested,
                            "server.actions.shortcuts",
                            Self::create_shortcuts,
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
                menu = menu.item(action(
                    owner,
                    "server.actions.reset",
                    Self::reset_selected_appearance,
                ));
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
