use super::*;

impl Manager {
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
            let start = visible
                .iter()
                .position(|&i| Some(i) == self.selected)
                .unwrap_or(end);
            if !extend {
                self.checked.clear();
            }
            self.checked
                .extend(&visible[start.min(end)..=start.max(end)]);
            cx.notify();
            return;
        }
        if extend {
            let data = &self.store.read(cx).data;
            if data.profile(id).is_none_or(Profile::unavailable) {
                return;
            }
            if self.checked.is_empty()
                && let Some(previous) = self.selected
                && previous != id
                && data.profile(previous).is_some_and(|p| !p.unavailable())
            {
                self.checked.insert(previous);
            }
            if !self.checked.remove(&id) {
                self.checked.insert(id);
            }
            cx.notify();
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
        self.selected = Some(id);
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
            if !single.map_or_else(|| self.checked.contains(&profile.id), |id| id == profile.id) {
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
            .any(|p| self.checked.contains(&p.id) && p.storage.is_some());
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
                        self.checked.len()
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
                                m.checked.clear();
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
                    }),
            )
            .into_any_element()
    }
}
