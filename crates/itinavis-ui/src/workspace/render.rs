use super::*;
use crate::actions::*;

impl Workspace {
    pub(crate) fn window_header(&self, root: Div, window: &Window, cx: &Context<Self>) -> Div {
        root.child(self.menu_bar(window, cx))
            .children(updates::render_update_result(cx))
            .when(
                !self.expanded && self.settings.bars.top && self.has_toolbar(menus::Bar::Top),
                |d| d.child(self.toolbar(menus::Bar::Top, window, cx)),
            )
    }

    pub(crate) fn window_footer(&self, root: Div, window: &Window, cx: &Context<Self>) -> Div {
        root.when(
            self.settings.buttons && self.has_toolbar(menus::Bar::Bottom),
            |d| d.child(self.toolbar(menus::Bar::Bottom, window, cx)),
        )
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        icons::use_window_scale(window, cx);
        if cx.platform_info().is_mac() {
            self.sync_native_menu(window, cx);
        }
        let aura = itinavis_files_ui::workspace_background(window.viewport_size(), window, cx);
        self.window_areas.retain_groups(&self.groups);
        if self.files.is_empty() {
            let empty = self.empty_window(aura, window, cx);
            return if self.settings.command {
                commands::without_target(empty, cx)
            } else {
                empty.into_any_element()
            };
        }
        if self.preview.is_some() {
            let size = window.viewport_size();
            let axis = if size.height > size.width {
                SplitAxis::Rows
            } else {
                SplitAxis::Columns
            };
            self.update_preview_layout(
                axis,
                self.solo || self.active_pane(cx).activity_expanded(cx),
            );
        }
        // Pinned commands belong to the title bar, even with the sidebar closed.
        self.ensure_library(window, cx);
        let command_bar = self
            .settings
            .command
            .then(|| self.bottom_command_bar(window, cx));
        let body = if self.expanded && self.shell().is_some() {
            self.terminal_tab_view(self.active, cx)
        } else {
            self.file_area(aura.as_ref(), window, cx)
        };
        let command_left = self.command_left.clone();
        let work_area = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(div().min_h_0().flex_1().child(body))
            .relative()
            .when_some(command_bar, |d, bar| d.child(commands::footer(bar, cx)))
            .child(
                canvas(
                    move |bounds, _, _| command_left.set(bounds.left()),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .map(Self::file_drag_events)
            .map(|root| self.window_tab_events(root, cx))
            .when_some(aura, |d, image| {
                d.child(
                    img(image)
                        .object_fit(ObjectFit::Fill)
                        .id("workspace-aura")
                        .test_support()
                        .absolute()
                        .inset_0()
                        .size_full(),
                )
            })
            .on_modifiers_changed(cx.listener(Self::track_alt))
            .on_modifiers_changed(cx.listener(|w, e: &ModifiersChangedEvent, _, cx| {
                if cx.has_active_drag() {
                    cx.notify();
                }
                if !e.modifiers.control {
                    w.ctrl_tab_cycle = None;
                }
                if !e.modifiers.shift {
                    w.cycling_panes_from_terminal = false;
                }
            }))
            .on_action(cx.listener(|w, _: &NewTab, win, cx| {
                w.keyboard_tab(
                    menus::Item::New.for_layout(w.settings.legacy_pane_keys),
                    win,
                    cx,
                )
            }))
            .on_action(cx.listener(|w, _: &SplitFiles, win, cx| {
                w.keyboard_tab(
                    menus::Item::Columns.for_layout(w.settings.legacy_pane_keys),
                    win,
                    cx,
                )
            }))
            .on_action(cx.listener(|w, _: &CloseTab, win, cx| {
                w.perform(
                    menus::Item::CloseTab.for_layout(w.settings.legacy_pane_keys),
                    win,
                    cx,
                )
            }))
            .on_action(cx.listener(|w, _: &CloseFiles, win, cx| {
                w.perform(
                    menus::Item::Close.for_layout(w.settings.legacy_pane_keys),
                    win,
                    cx,
                )
            }))
            .on_action(
                cx.listener(|w, _: &NextTab, win, cx| w.cycle_tabs_with_modifiers(false, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &PreviousTab, win, cx| {
                    w.cycle_tabs_with_modifiers(true, win, cx)
                }),
            )
            .on_action(cx.listener(|w, _: &ReopenTab, win, cx| w.reopen_tab(win, cx)))
            .on_action(
                cx.listener(|w, _: &Connect, win, cx| w.perform(menus::Item::Servers, win, cx)),
            )
            .on_action(
                cx.listener(|w, _: &Operations, win, cx| {
                    w.perform(menus::Item::Transfers, win, cx)
                }),
            )
            .on_action(
                cx.listener(|w, _: &Preferences, win, cx| {
                    w.perform(menus::Item::Settings, win, cx)
                }),
            )
            .on_action(cx.listener(Self::alt_menu))
            .capture_key_down(cx.listener(Self::menu_keys))
            .capture_key_down(cx.listener(Self::focus_list_filter))
            .when(self.floating_sidebar(), |d| {
                // Blank space and toolbar buttons need not take keyboard focus.
                // The panel, its popups and its toggle occlude this hitbox.
                d.capture_any_mouse_down(cx.listener(|w, _, win, cx| {
                    w.dismiss_sidebar(win, cx);
                }))
            })
            .map(|root| self.window_header(root, window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|w, _, _, cx| {
                            if w.dismiss_operations() {
                                cx.notify();
                            }
                        }),
                    )
                    .flex()
                    .child(self.with_servers(work_area.into_any_element(), window, cx)),
            )
            .when_some(self.settings_error.as_ref(), |d, e| {
                d.child(format!("{} · {e}", label("settings.error")))
            })
            .when_some(self.notice.clone(), |d, msg| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .text_sm()
                        .child(
                            div()
                                .id("status")
                                .flex_1()
                                .min_w_0()
                                .max_h_24()
                                .overflow_scroll()
                                .child(msg),
                        )
                        .child(
                            Button::new("dismiss")
                                .small()
                                .ghost()
                                .icon(IconName::Close)
                                .accessibility_label(label("common.dismiss"))
                                .on_click(cx.listener(|w, _, _, cx| {
                                    w.notice = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .map(|root| self.window_footer(root, window, cx))
            .children(self.operations_panel(cx))
            .into_any_element()
    }
}
