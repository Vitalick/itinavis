use super::*;
use gpui_kit::component::menu::PopupMenu;
use itinavis_ui_components::DropdownMenu;

impl Filter {
    fn caption(self) -> &'static str {
        match self {
            Self::All => "server.catalog.all",
            Self::Recent => "server.catalog.recent",
            Self::Favorites => "server.catalog.favorites",
            Self::Live => "server.catalog.live",
        }
    }
}

impl Manager {
    pub(in crate::remote::profiles) fn open_editor(
        &self,
        profile: Option<u64>,
        page: Page,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Self>> {
        let store = self.store.clone();
        let target = self.destination(cx);
        let chooser = self.dialog_id;
        self.owner
            .update(cx, |w, cx| {
                let anchor = if self.sidebar { w.active } else { self.anchor };
                let form = Self::dialog(store, anchor, page, profile, win, cx);
                form.update(cx, |m, cx| {
                    if profile.is_none() && page == Page::Account {
                        m.user.update(cx, |input, cx| {
                            input.set_value(w.settings.default_ssh_user.clone(), win, cx)
                        });
                        if !w.settings.default_ssh_key.is_empty() {
                            m.use_key(w.settings.default_ssh_key.clone(), win, cx);
                        }
                    }
                    m.chooser_id = chooser;
                    if let Destination::Split(axis) = target {
                        m.set_split(axis, win, cx);
                    }
                });
                form
            })
            .ok()
    }

    pub(super) fn open_profile_in(&self, group: String, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.open_editor(None, Page::Account, win, cx) {
            editor
                .read(cx)
                .group
                .clone()
                .update(cx, |f, cx| f.set_value(group, win, cx));
        }
    }

    pub(in crate::remote::profiles) fn open_batch(&self, win: &mut Window, cx: &mut Context<Self>) {
        self.open_editor(None, Page::Batch, win, cx);
    }

    pub(super) fn creation_items(
        menu: PopupMenu,
        owner: &WeakEntity<Self>,
        group: &str,
        disabled: bool,
        cx: &App,
    ) -> PopupMenu {
        let menu = Self::paste_item(menu, owner, group, disabled, cx);
        let add = owner.clone();
        let create = owner.clone();
        let group = group.to_owned();
        menu.when(storage_form::available_kinds().next().is_some(), |menu| {
            menu.item(
                PopupMenuItem::new(label("ssh.profile.new"))
                    .icon(assets::IconName::Plus)
                    .disabled(disabled)
                    .on_click(move |_, win, cx| {
                        let _ = add.update(cx, |m, cx| m.open_profile_in(group.clone(), win, cx));
                    }),
            )
        })
        .item(
            PopupMenuItem::new(label("server.groups.new"))
                .icon(assets::IconName::FolderPlus)
                .disabled(disabled)
                .on_click(move |_, win, cx| {
                    let _ = create.update(cx, |m, cx| m.group_dialog(None, win, cx));
                }),
        )
    }

    pub(super) fn action_menu(
        mut menu: PopupMenu,
        owner: &WeakEntity<Self>,
        win: &mut Window,
        cx: &mut Context<PopupMenu>,
        include_import: bool,
    ) -> PopupMenu {
        let Some(manager) = owner.upgrade() else {
            return menu;
        };
        let m = manager.read(cx);
        let store = m.store.read(cx);
        let disabled = store.busy || store.path.is_none();
        let empty = store.data.profiles.is_empty() && store.data.groups.is_empty();
        let action =
            |key, can_run: bool, callback: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                let weak = owner.clone();
                PopupMenuItem::new(label(key))
                    .disabled(!can_run)
                    .on_click(move |_, win, cx| {
                        let _ = weak.update(cx, |m, cx| callback(m, win, cx));
                    })
            };
        let side = m.sidebar;
        let show_tree = include_import && m.filter != Filter::Live;
        let right = m
            .owner
            .upgrade()
            .is_some_and(|w| w.read(cx).server_view.right);
        let can_undo = store.can_undo_import;
        let details = store.show_details;
        menu = Self::creation_items(menu, owner, "", disabled, cx);
        if include_import && !disabled && enabled(Plugin::Import) {
            let weak = owner.clone();
            menu = menu.submenu(label("legacy.menu"), win, cx, move |menu, _, _| {
                Self::import_items(menu, &weak, can_undo)
            });
        }
        menu = menu
            .separator()
            .item(
                action("server.show_details", true, |m, _, cx| {
                    m.store.update(cx, |s, cx| {
                        s.show_details = !s.show_details;
                        s.save_tree(cx);
                        cx.notify();
                    });
                })
                .checked(details),
            )
            .when(!disabled && SshChannels::current().any(), |menu| {
                Self::launch_menu(menu, owner, None, win, cx)
            })
            .when(SshChannels::current().any(), |menu| {
                menu.item(action(
                    "server.catalog.default_settings",
                    !disabled,
                    |m, w, cx| {
                        m.open_editor(None, Page::Defaults, w, cx);
                    },
                ))
                .item(action("keyring.title", true, |m, w, cx| {
                    m.keyring(false, w, cx)
                }))
            });
        if show_tree {
            menu = Self::tree_menu(menu, owner, win, cx);
        }
        if side {
            menu = menu
                .separator()
                .item(action(
                    if right {
                        "ssh.sidebar.left"
                    } else {
                        "ssh.sidebar.right"
                    },
                    true,
                    |m, _, cx| {
                        let _ = m.owner.update(cx, |w, cx| {
                            w.server_view.right = !w.server_view.right;
                            cx.notify();
                        });
                    },
                ))
                .item(action("ssh.sidebar.window", true, |m, win, cx| {
                    let _ = m.owner.update(cx, |w, cx| w.move_servers(win, cx));
                }));
        }
        menu.separator().item(
            action(
                "server.catalog.clear_catalog",
                !disabled && !empty,
                |m, w, cx| m.clear_catalog(w, cx),
            )
            .icon(assets::IconName::Trash),
        )
    }

    pub(super) fn heading(&self, cx: &Context<Self>) -> AnyElement {
        let pinned = self
            .owner
            .upgrade()
            .is_some_and(|w| w.read(cx).server_view.pinned);
        let pin = if pinned {
            "ssh.sidebar.unpin"
        } else {
            "ssh.sidebar.title"
        };
        let store = self.store.read(cx);
        let disabled = store.busy || store.path.is_none();
        let icon = |id: &'static str, icon: assets::IconName, key: &'static str| {
            Button::new(id)
                .ghost()
                .small()
                .icon(icon)
                .tooltip(label(key))
                .accessibility_label(label(key))
        };
        div()
            .id("server-heading")
            .test_support()
            .flex()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if self.sidebar {
                        label("server.catalog.profiles")
                    } else {
                        format!(
                            "{} · {}",
                            label("server.catalog.profiles"),
                            store.data.profiles.len()
                        )
                    }),
            )
            .when(storage_form::available_kinds().next().is_some(), |d| {
                d.child(
                    icon("ssh-new", assets::IconName::Plus, "ssh.profile.new")
                        .disabled(disabled)
                        .on_click(cx.listener(|m, _, win, cx| m.open_profile(None, win, cx))),
                )
            })
            .child(
                icon(
                    "server.groups.new",
                    assets::IconName::FolderPlus,
                    "server.groups.new",
                )
                .disabled(disabled)
                .on_click(cx.listener(|m, _, win, cx| m.group_dialog(None, win, cx))),
            )
            .child(
                icon("pin-servers", assets::IconName::Pin, pin)
                    .selected(pinned)
                    .toggled(pinned)
                    .on_click(cx.listener(|m, _, win, cx| m.pin(win, cx))),
            )
            .when(self.sidebar, |d| {
                d.child(
                    Button::new("server-hide")
                        .small()
                        .ghost()
                        .icon(IconName::Close)
                        .tooltip(label("ssh.sidebar.hide"))
                        .accessibility_label(label("ssh.sidebar.hide"))
                        .on_click(cx.listener(|m, _, win, cx| {
                            let _ = m.owner.update(cx, |w, cx| w.toggle_servers(win, cx));
                        })),
                )
            })
            .into_any_element()
    }

    pub(super) fn list_actions(&self, cx: &Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        div()
            .flex()
            .flex_shrink_0()
            .flex_wrap()
            .gap_1()
            .pt_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .when(enabled(Plugin::Import), |d| d.child(self.legacy_menu(cx)))
            .child(div().flex_1())
            .child(
                Button::new("server-manage")
                    .xsmall()
                    .ghost()
                    .label(label("server.catalog.manage"))
                    .dropdown_caret(true)
                    .dropdown_menu(move |menu, win, cx| {
                        Self::action_menu(menu, &owner, win, cx, false)
                    }),
            )
            .into_any_element()
    }

    fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.error = None;
        cx.notify();
    }

    pub(super) fn order(&self, alphabetic: bool, cx: &mut Context<Self>) {
        self.store.update(cx, |s, cx| {
            if s.alphabetic == alphabetic || s.path.is_none() {
                return;
            }
            s.alphabetic = alphabetic;
            s.save_tree(cx);
            cx.notify();
        });
    }

    pub(super) fn view_options(&self, narrow: bool, cx: &Context<Self>) -> AnyElement {
        let filter = self.filter;
        let owner = cx.weak_entity();
        let order = cx.weak_entity();
        let store = self.store.read(cx);
        let alphabetical = store.alphabetic;
        let order_label = |sorted| {
            if sorted {
                "server.catalog.by_name"
            } else {
                "server.catalog.manual"
            }
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .flex_wrap()
            .gap_1()
            .child(
                Button::new("server-filter")
                    .xsmall()
                    .ghost()
                    .label(label(filter.caption()))
                    .dropdown_caret(true)
                    .accessibility_label(label("server.catalog.filter"))
                    .dropdown_menu(move |mut menu, _, _| {
                        for entry in [Filter::All, Filter::Favorites, Filter::Recent, Filter::Live]
                        {
                            let weak = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(label(entry.caption()))
                                    .checked(filter == entry)
                                    .on_click(move |_, _, cx| {
                                        let _ = weak.update(cx, |m, cx| m.set_filter(entry, cx));
                                    }),
                            );
                        }
                        menu
                    }),
            )
            .child(div().flex_1())
            .when(matches!(filter, Filter::All | Filter::Favorites), |d| {
                d.child(
                    Button::new("server.catalog.sort")
                        .xsmall()
                        .ghost()
                        .map(|button| {
                            if narrow {
                                button.icon(if alphabetical {
                                    assets::IconName::ArrowDownAZ
                                } else {
                                    assets::IconName::ListOrdered
                                })
                            } else {
                                button.label(label(order_label(alphabetical)))
                            }
                        })
                        .dropdown_caret(!narrow)
                        .tooltip(format!(
                            "{} · {}",
                            label("server.catalog.sort"),
                            label(order_label(alphabetical))
                        ))
                        .accessibility_label(label("server.catalog.sort"))
                        .dropdown_menu(move |mut menu, _, _| {
                            for sorted in [true, false] {
                                let weak = order.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(label(order_label(sorted)))
                                        .checked(alphabetical == sorted)
                                        .on_click(move |_, _, cx| {
                                            let _ = weak.update(cx, |m, cx| m.order(sorted, cx));
                                        }),
                                );
                            }
                            menu
                        }),
                )
            })
            .when(filter != Filter::Live, |d| {
                d.child(
                    Button::new("server-check-mode")
                        .ghost()
                        .xsmall()
                        .icon(assets::IconName::ListChecks)
                        .selected(store.show_checks)
                        .toggled(store.show_checks)
                        .accessibility_label(label("server.marks"))
                        .tooltip(label("server.marks"))
                        .on_click(cx.listener(|m, _, _, cx| {
                            m.store.update(cx, |s, cx| {
                                s.show_checks = !s.show_checks;
                                cx.notify();
                            });
                        })),
                )
            })
            .into_any_element()
    }

    pub(super) fn selection_bar(&self, narrow: bool, cx: &Context<Self>) -> AnyElement {
        let store = self.store.read(cx);
        let (marked, total) = self.matching_state(cx);
        let count = store.mark_count();
        let remove = if count == 0 {
            label("server.catalog.remove_current")
        } else {
            format!("{} ({count}) · Del", label("server.edit.remove_many"))
        };
        // Only the selection controls wrap. The trash button keeps its own slot.
        let controls = div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap_1()
            .when(store.show_checks, |d| {
                d.pl_1().child(
                    Checkbox::new("server-toggle-selection")
                        .accessibility_label(label("server.selection.select_all"))
                        .checked(total > 0 && marked == total)
                        .mixed(marked > 0 && marked < total)
                        .disabled(store.busy || total == 0)
                        .on_change(cx.listener(|m, on: &bool, _, cx| m.set_matching(*on, cx))),
                )
            })
            .child(
                itinavis_ui_components::ButtonGroup::new("server-selection-actions")
                    .xsmall()
                    .child(
                        Button::new("server-select-all")
                            .when(narrow, |button| button.px_0p5())
                            .label(label("server.selection.select_all"))
                            .disabled(store.busy || marked == total)
                            .on_click(cx.listener(|m, _, _, cx| m.check_matching(cx))),
                    )
                    .child(
                        Button::new("server-clear-selection")
                            .when(narrow, |button| button.px_0p5())
                            .label(label(if narrow {
                                "server.selection.clear_short"
                            } else {
                                "server.selection.clear_all"
                            }))
                            .accessibility_label(label("server.selection.clear_all"))
                            .disabled(store.mark_count() == 0)
                            .tooltip(label("server.selection.clear_selection"))
                            .on_click(cx.listener(|m, _, _, cx| m.clear_marks(cx))),
                    ),
            );
        div()
            .flex()
            .flex_shrink_0()
            .items_start()
            .gap_0p5()
            .pl_1()
            .border_l_1()
            .border_color(gpui_kit::transparent_black())
            .on_key_down(cx.listener(|m, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key == "delete" && m.store.read(cx).mark_count() > 0 {
                    m.remove_current(win, cx);
                    cx.stop_propagation();
                }
            }))
            .child(controls)
            .child(
                Button::new("server-remove-current")
                    .ghost()
                    .xsmall()
                    .icon(assets::IconName::Trash)
                    .accessibility_label(remove.clone())
                    .tooltip(remove)
                    .disabled(!self.can_remove_current(cx))
                    .on_click(cx.listener(|m, _, win, cx| m.remove_current(win, cx))),
            )
            .into_any_element()
    }
}
