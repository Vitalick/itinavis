use super::*;

#[derive(Clone, Copy)]
pub(super) struct TabView {
    pub width: Pixels,
    pub slot_width: Option<Pixels>,
    pub available_width: Pixels,
    pub dx: Pixels,
    pub preview: bool,
    pub vacated: bool,
    pub marked: bool,
    pub selected: bool,
    pub focused: bool,
    pub lift: f32,
}

impl Workspace {
    pub(super) fn tab_text(&self, id: TabId, name: String, win: &Window, cx: &App) -> AnyElement {
        let slot = &self.files[&id];
        let view = div()
            .min_w_0()
            .when(self.settings.tab_bar.width != TabWidth::Title, |d| {
                d.flex_1()
            });
        let view = if slot.terminal_tab && self.is_command_recipient(id, cx) {
            view.id(("recipient-underline", id))
                .test_support()
                .underline()
        } else {
            view.id(("tab-title", id)).test_support()
        };
        // Keep the connection number and the last directory visible even
        // when the profile name or one of its parent folders is very long.
        let live = slot.session.as_ref().filter(|_| slot.attempt.is_none());
        let number = live
            .filter(|_| slot.connection_number > 1)
            .map(|_| format!("{:02}", slot.connection_number));
        let base = live
            .map(|s| slot.title.as_ref().unwrap_or(&s.name).clone())
            .or_else(|| {
                slot.resume
                    .as_ref()
                    .map(|r| slot.title.clone().unwrap_or_else(|| r.caption()))
            });
        if let Some(base) = base {
            let prefix = number
                .as_ref()
                .map_or_else(|| base.clone(), |n| format!("{base} {n}"));
            let tail = name
                .strip_prefix(&prefix)
                .and_then(|s| s.strip_prefix(" · "))
                .map(str::to_owned);
            if number.is_some() || tail.is_some() {
                let view = view.h_full().overflow_hidden().when(
                    self.settings.tab_bar.width == TabWidth::Title,
                    |d| {
                        let width = text_width(win, &name, win.rem_size() * 0.75);
                        d.w(width
                            + if number.is_some() {
                                win.rem_size()
                            } else {
                                px(5.)
                            })
                    },
                );
                return view
                    .child(container_query(move |size, win, cx| {
                        let font_size = win.text_style().font_size.to_pixels(win.rem_size());
                        let measure = |s: &str| text_width(win, s, font_size);
                        let badge = number
                            .as_deref()
                            .map_or(px(0.), |n| measure(n) + win.rem_size() * 0.75 + px(3.));
                        let separator = if tail.is_some() {
                            measure("·") + win.rem_size() * 0.5
                        } else {
                            px(0.)
                        };
                        let room = (size.width - separator - badge).max(px(0.));
                        // Reserve just the final folder when the complete path
                        // competes with the connection name for horizontal space.
                        let last = tail.as_deref().map_or(px(0.), |path| {
                            let leaf = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
                            measure(path)
                                .min(measure(&format!("…/{leaf}")))
                                .min(room * 0.52)
                        });
                        let first = measure(&base).min(room - last);
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .id(("tab-profile", id))
                                    .test_support()
                                    .w(first)
                                    .flex_shrink_0()
                                    .truncate()
                                    .child(base),
                            )
                            .when_some(number, |d, ordinal| {
                                d.child(
                                    div()
                                        .id(("tab-number", id))
                                        .test_support()
                                        .aria_label(ordinal.clone())
                                        .flex_shrink_0()
                                        .px_1()
                                        .rounded_sm()
                                        .border_1()
                                        .border_color(cx.theme().border)
                                        .bg(cx.theme().muted)
                                        .text_color(cx.theme().foreground)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(ordinal),
                                )
                            })
                            .when_some(tail, |d, tail| {
                                d.child("·").child(
                                    div()
                                        .id(("tab-path", id))
                                        .test_support()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_ellipsis_start()
                                        .child(tail),
                                )
                            })
                    }))
                    .into_any_element();
            }
        }
        view.truncate().child(name).into_any_element()
    }

    // Account for the actual semibold label, two padding insets and one flex gap.
    fn privilege_width(&self, id: TabId, win: &Window, cx: &App) -> Pixels {
        let Some(marker) = self.files[&id].privilege_marker(cx) else {
            return px(0.);
        };
        let mut run = win.text_style().to_run(marker.len());
        run.font.weight = FontWeight::SEMIBOLD;
        win.text_system()
            .shape_line(marker.into(), win.rem_size() * 0.625, &[run], None)
            .width
            .ceil()
            + win.rem_size() * 0.75
    }

    pub(super) fn full_tab_width(&self, id: TabId, win: &Window, cx: &App) -> Pixels {
        let rem = win.rem_size();
        let slot = &self.files[&id];
        let tag = slot
            .tab_badge(cx)
            .map_or(px(0.), |b| text_width(win, b.tag, rem * 0.625) + rem);
        let extra = if slot.connection_number > 1 {
            rem
        } else {
            px(0.)
        };
        text_width(win, &self.display_name(id, cx), rem * 0.75)
            + tag
            + rem * 4.75
            + extra
            + self.privilege_width(id, win, cx)
    }

    pub(super) fn active_tab_indicator(&self, cx: &App) -> Div {
        div()
            .absolute()
            .when(self.settings.tab_bar.bottom, |d| d.bottom_0())
            .when(!self.settings.tab_bar.bottom, |d| d.top_0())
            .left_2()
            .right_2()
            .rounded_full()
            .h(px(2.))
            .bg(cx.theme().primary)
    }

    pub(super) fn draggable_tab_title<E: StatefulInteractiveElement>(
        &self,
        tab: E,
        group: PaneId,
        id: TabId,
        width: Pixels,
        cx: &Context<Self>,
    ) -> E {
        let stationary = (self.groups[&group].tabs.len() == 1).then_some(group);
        let drag_owner = cx.weak_entity();
        tab.on_drag(Drag::Tab(id), move |drag, offset, win, cx| {
            let workspace = drag_owner.upgrade();
            let w = workspace.as_ref().map(|w| w.read(cx));
            let moving = w
                .and_then(|w| w.groups.get(&group))
                .map_or_else(|| vec![id], |g| g.moving(id));
            let bounds = w
                .and_then(|w| w.window_areas.tab_bounds(group, id))
                .unwrap_or_else(|| {
                    Bounds::new(
                        win.mouse_position() - offset,
                        size(width, win.rem_size() * 1.875),
                    )
                });
            let press = w
                .and_then(|w| w.groups.get(&group))
                .and_then(|g| g.lifts.borrow().press_origin)
                .filter(|(tab, _)| *tab == id)
                .map_or(bounds.origin + offset, |(_, p)| p);
            let preview = DragPreview::Tabs {
                owner: drag_owner.clone(),
                group,
                grabbed: id,
                bounds,
                offset: press - bounds.origin,
            };
            cx.stop_propagation();
            win.refresh();
            Badge::start(preview, *drag, moving, stationary, win, cx)
        })
    }

    pub(super) fn render_tab(
        &self,
        group: PaneId,
        id: TabId,
        view: TabView,
        layout: TabLayout,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let slot = &self.files[&id];
        let TabView {
            width,
            slot_width,
            available_width,
            preview,
            vacated,
            marked,
            selected,
            focused,
            dx,
            lift,
        } = view;
        let margin = rems(0.375 - lift * 0.25);
        let compact = available_width < win.rem_size() * 10. + self.privilege_width(id, win, cx);
        // The hover outline gives way to the active tab's focus stripe.
        let outline = (lift / lift::HOVER_LIFT).min((1. - lift) / (1. - lift::HOVER_LIFT));
        let name = self.display_name(id, cx);
        let privilege = slot.privilege_marker(cx);
        let badge = slot.tab_badge(cx);
        let owner = cx.weak_entity();
        let icon = if self.locked(id, cx) {
            assets::IconName::Lock
        } else if slot.pinned {
            assets::IconName::Pin
        } else if slot.pane.read(cx).is_search() {
            assets::IconName::Search
        } else if slot.pane.read(cx).is_analysis() {
            assets::IconName::ChartPie
        } else if slot.pane.read(cx).path_locked() {
            assets::IconName::Lock
        } else if badge.is_some_and(|b| b.terminal) {
            assets::IconName::SquareTerminal
        } else {
            assets::IconName::Folder
        };
        let batch = marked && self.groups[&group].marked.len() > 1;
        let show_reconnect_button = if batch {
            self.can_batch_reconnect_tab(id, cx)
        } else {
            self.can_reconnect_tab(id, cx)
        };
        let close_label = if batch {
            "tabs.close_selected"
        } else {
            "tabs.close"
        };
        let show_close_button = !self.locked(id, cx) && !slot.pinned;
        let floating = matches!(layout, TabLayout::Floating | TabLayout::Detached);
        let tab = div()
            .id(if floating {
                ("floating-tab", id)
            } else if preview && marked {
                ("tab-batch-gap", id)
            } else if preview {
                ("tab-gap", group)
            } else {
                ("tab", id)
            })
            .test_support()
            .role(Role::Tab)
            .aria_label(
                privilege.map_or_else(|| name.clone(), |marker| format!("{marker} · {name}")),
            )
            .when_some(badge, |d, b| d.aria_description(b.description()))
            .aria_selected(marked || selected)
            .flex()
            .items_center()
            .min_w_0()
            .when(self.settings.tab_bar.width == TabWidth::Equal, |d| {
                d.flex_1().max_w(width)
            })
            .when(self.settings.tab_bar.width == TabWidth::Fixed, |d| {
                d.w(width)
            })
            .when(self.settings.tab_bar.width == TabWidth::Title, |d| {
                d.w_auto().min_w(rems(6.)).max_w(width)
            })
            .when_some(slot_width, |d, width| {
                d.flex_none().min_w_0().max_w(width).w(width)
            })
            .relative()
            .left(dx)
            .h(rems(1.625 + lift * 0.25))
            .gap_1()
            .px(if compact { rems(0.25) } else { rems(0.625) })
            .cursor_pointer()
            .text_xs()
            .border_l_1()
            .border_r_1()
            .when(!self.settings.tab_bar.bottom, |d| {
                d.mt(margin)
                    .rounded_tl(px(10.))
                    .rounded_tr(px(10.))
                    .border_t_1()
            })
            .when(self.settings.tab_bar.bottom, |d| {
                d.mb(margin)
                    .rounded_bl(px(10.))
                    .rounded_br(px(10.))
                    .border_b_1()
            })
            .when(floating, |d| d.mt_0().mb_0().bg(cx.theme().background))
            .when(layout == TabLayout::Detached, |d| {
                d.rounded(px(10.)).border_1().shadow_md()
            })
            .when(layout == TabLayout::Fitted, |d| {
                d.flex_none()
                    .size_full()
                    .min_w_0()
                    .max_w_full()
                    .mt_0()
                    .mb_0()
            })
            .border_color(cx.theme().border.opacity(0.70 + 0.30 * outline))
            .text_color(
                cx.theme()
                    .tab_foreground
                    .blend(cx.theme().tab_active_foreground.opacity(lift)),
            )
            .when(selected, |d| {
                d.text_color(cx.theme().tab_active_foreground)
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(focused && !floating, |d| {
                        d.child(self.active_tab_indicator(cx))
                    })
            })
            .when(marked, |d| {
                d.when(!floating, |d| d.bg(cx.theme().foreground.opacity(0.06)))
                    .border_color(cx.theme().muted_foreground)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!preview, |d| lift::Lifts::track(d, group, id, cx))
            .when(vacated, |d| d.opacity(0.))
            .active(|s| s.border_color(cx.theme().primary))
            .when_some(privilege, |d, marker| {
                d.child(Self::privilege_badge(id, marker, cx))
            })
            .when(show_reconnect_button, |d| {
                d.child(
                    Button::new(("tab-reconnect", id))
                        .disabled(preview)
                        .xsmall()
                        .ghost()
                        .icon(assets::IconName::RefreshCw)
                        .tooltip(label("tabs.status.reconnect"))
                        .accessibility_label(label("tabs.status.reconnect"))
                        .on_click(cx.listener(move |w, _, win, cx| {
                            cx.stop_propagation();
                            w.reconnect_selection(id, win, cx);
                        })),
                )
            })
            .when(
                privilege.is_none()
                    && !show_reconnect_button
                    && (!slot.terminal_tab || slot.pinned || marked || self.locked(id, cx))
                    && (marked
                        || !compact
                        || badge.is_none()
                        || slot.pinned
                        || self.locked(id, cx)),
                |d| {
                    if marked && !slot.pinned && !self.locked(id, cx) {
                        return d
                            .child(
                                Icon::new(IconName::Check)
                                    .small()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .when(floating && !slot.terminal_tab, |d| {
                                if icon == assets::IconName::Folder {
                                    d.child(slot.pane.read(cx).current_folder_icon())
                                } else {
                                    d.child(Icon::new(icon).small())
                                }
                            });
                    }
                    if icon == assets::IconName::Folder {
                        d.child(slot.pane.read(cx).current_folder_icon())
                    } else {
                        d.child(Icon::new(icon).small().text_color(if focused {
                            cx.theme().link
                        } else {
                            cx.theme().muted_foreground
                        }))
                    }
                },
            )
            .when(slot.terminal_tab, |d| {
                self.recipient_indicator(d, id, badge.filter(|_| compact), preview, win, cx)
            })
            .when_some(badge.filter(|_| !compact || !slot.terminal_tab), |d, b| {
                d.child(b.strip_badge(id, compact, cx))
            })
            .child(self.tab_text(id, name.clone(), win, cx));
        if preview {
            // Use the real padding and text metrics in every sizing mode.
            return tab
                .when(show_close_button, |d| {
                    d.child(
                        Button::new(("preview-close-gap", id))
                            .xsmall()
                            .ghost()
                            .icon(IconName::Close)
                            .disabled(true),
                    )
                })
                .into_any_element();
        }
        self.file_drop_target(tab, id, true, cx)
            .tooltip(Self::tab_hint(id, cx))
            .when(show_close_button, |d| {
                d.child(
                    Button::new(("tab-close", id))
                        .xsmall()
                        .ghost()
                        .icon(IconName::Close)
                        .tooltip(label(close_label))
                        .accessibility_label(label(close_label))
                        .on_click(cx.listener(move |w, _, win, cx| {
                            cx.stop_propagation();
                            w.close_tab_selection(id, win, cx)
                        })),
                )
            })
            .on_click(cx.listener(move |w, e: &ClickEvent, win, cx| {
                let modifiers = e.modifiers();
                if modifiers.shift || modifiers.control || modifiers.platform {
                    w.clear_tab_marks_except(Some(group), cx);
                    if let Some(data) = w.groups.get_mut(&group).filter(|g| g.tabs.contains(&id)) {
                        data.mark(id, modifiers);
                        cx.notify();
                    }
                } else if e.click_count() == 2 && !win.has_active_dialog(cx) {
                    match w.settings.tab_bar.double_click {
                        DoubleClick::Rename => {
                            if w.files.get(&id).is_some_and(|slot| slot.attempt.is_none()) {
                                w.title_dialog(id, win, cx);
                            }
                        }
                        DoubleClick::None => w.select_single_tab(id, win, cx),
                        DoubleClick::Close => w.close_tab_selection(id, win, cx),
                        DoubleClick::Duplicate => w.create_tab(id, None, win, cx),
                        DoubleClick::Move => w.new_window(Some(id), win, cx),
                    }
                } else {
                    w.select_single_tab(id, win, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |w, _, win, cx| w.close_tab_selection(id, win, cx)),
            )
            .map(|tab| self.draggable_tab_title(tab, group, id, width, cx))
            .context_menu(move |menu, win, cx| {
                let Some(owner) = owner.upgrade() else {
                    return menu;
                };
                Self::tab_actions(&owner, id, menu, win, cx)
            })
            .into_any_element()
    }
}
