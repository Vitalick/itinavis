use super::*;
use gpui_kit::component::button::ButtonVariant;
use std::rc::Rc;

#[cfg(test)]
mod tests;

/// Freeze the exact rows shown in the confirmation. One-row commands never
/// implicitly expand to the current selection, even if it changes later.
struct Removal {
    ids: BTreeSet<u64>,
    profiles: Vec<Profile>,
    from_selection: bool,
}

impl Removal {
    fn new(data: &Catalog, checked: &BTreeSet<u64>, single: Option<u64>) -> Option<Self> {
        let ids = single.map_or_else(|| checked.clone(), |id| BTreeSet::from([id]));
        let profiles: Vec<_> = data
            .profiles
            .iter()
            .filter(|p| ids.contains(&p.id))
            .cloned()
            .collect();
        (!ids.is_empty() && profiles.len() == ids.len()).then_some(Self {
            ids,
            profiles,
            from_selection: single.is_none(),
        })
    }

    fn apply(&self, data: &Catalog, checked: &BTreeSet<u64>) -> Result<Catalog, &'static str> {
        if (self.from_selection && checked != &self.ids)
            || !data
                .profiles
                .iter()
                .filter(|p| self.ids.contains(&p.id))
                .eq(&self.profiles)
        {
            return Err("server_delete_changed");
        }
        let mut next = data.clone();
        next.remove(&self.ids);
        Ok(next)
    }
}

impl Manager {
    pub(super) fn remove_profiles(
        &mut self,
        single: Option<u64>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = self.store.read(cx);
        if store.busy || store.path.is_none() {
            return;
        }
        let Some(removal) = Removal::new(&store.data, &store.checked, single) else {
            self.error = Some("server_delete_changed");
            cx.notify();
            return;
        };
        let owner = cx.weak_entity();
        let workspace = self.owner.clone();
        let removal = Rc::new(removal);
        win.open_alert_dialog(cx, move |dialog, win, cx| {
            let owner = owner.clone();
            let removal = removal.clone();
            let count = removal.profiles.len();
            let active = workspace.upgrade().map_or(0, |w| {
                w.read(cx)
                    .files
                    .values()
                    .filter(|tab| {
                        tab.session
                            .as_ref()
                            .and_then(|s| s.profile)
                            .is_some_and(|id| removal.ids.contains(&id))
                    })
                    .count()
            });
            let title = if count == 1 {
                label("server_delete")
            } else {
                format!("{} · {count}", label("server_delete_many"))
            };
            dialog
                .confirm()
                .width((win.viewport_size().width - px(32.)).min(win.rem_size() * 32.))
                .title(title)
                .button_props(buttons("menu_delete").ok_variant(ButtonVariant::Danger))
                .child(
                    div()
                        .id("server-remove-list")
                        .max_h((win.viewport_size().height * 0.4).min(win.rem_size() * 17.))
                        .overflow_y_scroll()
                        .text_sm()
                        .children(removal.profiles.iter().map(|p| {
                            let name = if p.group.is_empty() {
                                p.name.clone()
                            } else {
                                format!("{}/{}", p.group, p.name)
                            };
                            div()
                                .id(("server-remove-item", p.id as usize))
                                .test_support()
                                .py_1()
                                .child(div().child(name))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(p.caption()),
                                )
                        })),
                )
                .when(active != 0, |dialog| {
                    dialog.child(
                        div()
                            .id("server-remove-live")
                            .test_support()
                            .text_sm()
                            .child(format!("{} · {active}", label("server_delete_live"))),
                    )
                })
                .on_ok(move |_, win, cx| {
                    let _ = owner.update(cx, |m, cx| {
                        let store = m.store.read(cx);
                        if !store.busy
                            && store.path.is_some()
                            && let Ok(next) = removal.apply(&store.data, &store.checked)
                        {
                            m.persist(next, None, win, cx);
                        } else {
                            m.error = Some("server_delete_changed");
                            cx.notify();
                        }
                    });
                    true
                })
        });
    }

    pub(super) fn select_server(
        &mut self,
        id: u64,
        event: &ClickEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.modifiers();
        let extend = modifiers.control || modifiers.platform;
        if modifiers.shift {
            let visible = self.visible_servers(cx);
            let Some(end) = visible.iter().position(|&i| i == id) else {
                return;
            };
            let cursor = self.tree_cursor(cx);
            let start = visible
                .iter()
                .position(|&i| Some(i) == cursor)
                .unwrap_or(end);
            self.check(cx, |selected| {
                if !extend {
                    selected.clear();
                }
                selected.extend(&visible[start.min(end)..=start.max(end)]);
            });
            return;
        }
        if extend {
            let data = &self.store.read(cx).data;
            if data.profile(id).is_none_or(Profile::unavailable) {
                return;
            }
            let previous = self.tree_cursor(cx).filter(|&old| {
                old != id
                    && self.store.read(cx).checked.is_empty()
                    && self.visible_servers(cx).contains(&old)
            });
            self.check(cx, |selected| {
                if selected.is_empty() {
                    selected.extend(previous);
                }
                if !selected.remove(&id) {
                    selected.insert(id);
                }
            });
            return;
        }
        if event.click_count() == 2 {
            let Some(profile) = self.store.read(cx).data.profile(id) else {
                return;
            };
            let mode = if profile.storage.is_some() {
                Mode::Files
            } else {
                Mode::Both
            };
            self.open_servers(Some(id), mode, win, cx);
            return;
        }
        if !self.sidebar && self.page != Page::Summary {
            // Drop all credentials from the previous editor, including storage keys.
            self.fill_editor(None, win, cx);
        }
        self.page = Page::Summary;
        self.point_to(id, cx);
        self.error = None;
        cx.notify();
    }

    pub(super) fn open_servers(
        &mut self,
        single: Option<u64>,
        mode: Mode,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let anchor = if self.sidebar {
            owner.read(cx).active
        } else {
            self.anchor
        };
        let store = self.store.read(cx);
        if store.busy {
            return;
        }
        let mut requests = Vec::new();
        for profile in &store.data.profiles {
            if !single.map_or_else(
                || store.checked.contains(&profile.id),
                |id| id == profile.id,
            ) {
                continue;
            }
            if profile.unavailable() {
                self.error = Some("storage_unknown");
                cx.notify();
                return;
            }
            if mode != Mode::Files && profile.storage.is_some() {
                self.error = Some("server_files_only");
                cx.notify();
                return;
            }
            let mut request = Request::from_profile(profile, &store.data, anchor);
            // Row actions override the resolved mode for this attempt only.
            request.prefs.mode = Some(mode);
            request.target = self.profile_destination(cx);
            requests.push(request);
        }
        if requests.is_empty() {
            return;
        }
        if !self.sidebar {
            win.close_dialog(cx);
        }
        let owner = self.owner.clone();
        let store = self.store.clone();
        win.defer(cx, move |win, cx| {
            Self::queue_profiles(owner, store, requests, win, cx)
        });
    }

    pub(super) fn connect_button(
        &self,
        key: impl Into<ElementId>,
        single: Option<u64>,
        mode: Mode,
        storage: bool,
        cx: &Context<Self>,
    ) -> Button {
        let (caption, hint) = match mode {
            Mode::Files if storage => (label("server_files"), "server_open_files"),
            Mode::Files => ("SFTP".to_owned(), "server_open_sftp"),
            Mode::Terminal => ("SSH".to_owned(), "server_open_ssh"),
            Mode::Both => (label("server_pair"), "server_open_pair"),
        };
        let hint = label(hint);
        Button::new(key)
            .xsmall()
            .label(caption)
            .tooltip(hint.clone())
            .accessibility_label(hint)
            .disabled(self.store.read(cx).busy)
            .on_click(cx.listener(move |m, _, win, cx| m.open_servers(single, mode, win, cx)))
    }

    pub(super) fn summary(&self, cx: &Context<Self>) -> AnyElement {
        let data = &self.store.read(cx).data;
        let Some(p) = self.selected.and_then(|id| data.profile(id)) else {
            return div().child(label("ssh_missing_profile")).into_any_element();
        };
        let id = p.id;
        let storage = p.storage.is_some();
        div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .p_3()
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(p.name.clone()),
            )
            .child(div().max_w_full().truncate().child(p.caption()))
            .when(!p.unavailable(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(self.connect_button(
                            "server-summary-files",
                            Some(id),
                            Mode::Files,
                            storage,
                            cx,
                        ))
                        .when(!storage, |d| {
                            d.child(self.connect_button(
                                "server-summary-ssh",
                                Some(id),
                                Mode::Terminal,
                                false,
                                cx,
                            ))
                            .child(self.connect_button(
                                "server-summary-pair",
                                Some(id),
                                Mode::Both,
                                false,
                                cx,
                            ))
                        }),
                )
                .when(!storage, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label("server_double_click")),
                    )
                })
                .child(
                    Button::new("server-edit-settings")
                        .small()
                        .label(label("ssh_edit"))
                        .on_click(cx.listener(move |m, _, win, cx| m.choose(Some(id), win, cx))),
                )
            })
            .into_any_element()
    }

    pub(super) fn selection_actions(&self, cx: &Context<Self>) -> AnyElement {
        let store = self.store.read(cx);
        let storage = store
            .data
            .profiles
            .iter()
            .any(|p| store.checked.contains(&p.id) && p.storage.is_some());
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(format!(
                        "{} · {}",
                        label("server_open_many"),
                        store.checked.len()
                    ))
                    .child(div().flex_1())
                    .when(!self.sidebar && !storage, |d| {
                        d.child(
                            Button::new("server-batch")
                                .xsmall()
                                .label(label("server_edit_many"))
                                .disabled(store.busy)
                                .on_click(cx.listener(|m, _, win, cx| {
                                    m.choose(None, win, cx);
                                    m.page = Page::Batch;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        Button::new("server-clear-selection")
                            .xsmall()
                            .ghost()
                            .icon(IconName::Close)
                            .tooltip(label("server_clear_selection"))
                            .accessibility_label(label("server_clear_selection"))
                            .on_click(cx.listener(|m, _, win, cx| {
                                m.check(cx, BTreeSet::clear);
                                if m.page == Page::Batch {
                                    m.choose(None, win, cx);
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .items_center()
                    .child(self.connect_button("server-open-files", None, Mode::Files, storage, cx))
                    .when(!storage, |d| {
                        d.child(self.connect_button(
                            "server-open-ssh",
                            None,
                            Mode::Terminal,
                            false,
                            cx,
                        ))
                        .child(self.connect_button(
                            "server-open-many",
                            None,
                            Mode::Both,
                            false,
                            cx,
                        ))
                    })
                    .when(storage, |d| {
                        d.child(div().text_xs().child(label("server_files_only")))
                    })
                    .child(
                        Button::new("server-remove-checked")
                            .xsmall()
                            .ghost()
                            .icon(assets::IconName::Trash)
                            .label(label("menu_delete"))
                            .accessibility_label(label("server_remove_many"))
                            .disabled(store.busy || store.path.is_none())
                            .on_click(
                                cx.listener(|m, _, win, cx| m.remove_profiles(None, win, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }
}
