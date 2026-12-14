use super::*;
use crate::settings::{DoubleClick, TabWidth};
use gpui_kit::base::{Transition, transition};
use gpui_kit::component::{Icon, menu::ContextMenuExt};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Copy)]
enum Drag {
    Group(PaneId),
    Tab(TabId),
}

struct Badge(String);

#[derive(Clone, Copy)]
enum Preview {
    Region(Bounds<Pixels>),
    Insertion(Bounds<Pixels>),
}

fn destination(mut pane: Bounds<Pixels>, place: Placement) -> Bounds<Pixels> {
    if let Some((axis, before)) = place.edge() {
        let (origin, extent) = match axis {
            SplitAxis::Columns => (&mut pane.origin.x, &mut pane.size.width),
            SplitAxis::Rows => (&mut pane.origin.y, &mut pane.size.height),
        };
        *extent *= 0.5;
        if !before {
            *origin += *extent;
        }
    }
    pane
}

// Use the measured positions for both paint and release. A tab belongs to
// the slot on the left through its midpoint and to the right past it.
fn insertion(tabs: &[Bounds<Pixels>], x: Pixels) -> Option<(usize, Bounds<Pixels>)> {
    let first = tabs.first()?;
    let index = tabs.partition_point(|tab| tab.center().x < x);
    let edge = match index {
        0 => first.left(),
        i if i == tabs.len() => tabs[i - 1].right(),
        i => (tabs[i - 1].right() + tabs[i].left()) * 0.5,
    };
    Some((
        index,
        Bounds::new(
            point(edge - px(1.), first.top()),
            size(px(2.), first.size.height),
        ),
    ))
}

fn paint_insertion(line: Bounds<Pixels>, win: &mut Window, cx: &App) {
    let color = cx.theme().link;
    win.paint_quad(fill(line, color));
    let x = line.center().x;
    let radius = line.size.height * 0.18;
    for (edge, delta) in [(line.top(), radius), (line.bottom(), -radius)] {
        let mut arrow = PathBuilder::fill();
        arrow.move_to(point(x - radius, edge));
        arrow.line_to(point(x + radius, edge));
        arrow.line_to(point(x, edge + delta));
        arrow.close();
        if let Ok(path) = arrow.build() {
            win.paint_path(path, color);
        }
    }
}

struct DockDrag {
    badge: WeakEntity<Badge>,
    source: Drag,
    stationary: Option<PaneId>,
    // Measure the whole pane before its child hit regions are prepainted.
    pane: Cell<Bounds<Pixels>>,
    target: Cell<Option<Preview>>,
}
impl Global for DockDrag {}

impl Badge {
    fn start(name: &str, source: Drag, stationary: Option<PaneId>, cx: &mut App) -> Entity<Self> {
        let badge = cx.new(|_| Self(name.to_owned()));
        cx.set_global(DockDrag {
            badge: badge.downgrade(),
            source,
            stationary,
            pane: Cell::default(),
            target: Cell::new(None),
        });
        badge
    }

    fn active(group: PaneId, cx: &App) -> bool {
        // The drag preview is retained by GPUI exactly while its gesture is active.
        // Other drags, such as a file column header, must reach their own drop targets.
        cx.has_active_drag()
            && cx.try_global::<DockDrag>().is_some_and(|drag| {
                drag.stationary != Some(group) && drag.badge.upgrade().is_some()
            })
    }
}

impl Render for Badge {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let target = cx.global::<DockDrag>().target.take();
        let title = div()
            .id("tab-drag-title")
            .test_support()
            .rounded_md()
            .py_1()
            .px_3()
            .text_sm()
            .shadow_md()
            // Drag overlays don't inherit the workspace's foreground.
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .border_1()
            .border_color(cx.theme().list_active_border)
            .child(self.0.clone());
        div()
            .when_some(target, |d, target| {
                let Preview::Region(target) = target else {
                    return d;
                };
                // A single, pointer-transparent outline can move between panes
                // without being clipped by a split. Hit boxes never move with it.
                let motion = cx.theme().motion_tokens();
                let policy =
                    Transition::new(motion.duration_fast).easing(motion.easing_move.clone());
                let bounds = transition("dock-preview", target, policy, win, cx);
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, win, cx| {
                            let color = cx.theme().link;
                            win.paint_quad(quad(
                                bounds,
                                cx.theme().radius,
                                color.opacity(0.13),
                                px(2.),
                                color,
                                BorderStyle::Solid,
                            ));
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .child(title)
            .when_some(target, |d, target| {
                // Paint the arrow above the floating tab title, which can
                // otherwise cover the right edge when the pointer is close.
                let Preview::Insertion(line) = target else {
                    return d;
                };
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, win, cx| {
                            paint_insertion(line, win, cx);
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
}

impl Workspace {
    fn title_dialog(&self, id: TabId, win: &mut Window, cx: &mut Context<Self>) {
        let value = self.files[&id].title.clone().unwrap_or_default();
        let automatic = self.display_name(id, cx);
        let owner = cx.weak_entity();
        let field = cx.new(|cx| {
            let mut field = InputState::new(win, cx)
                .placeholder(automatic)
                .default_value(value);
            field.select_all(win, cx);
            field.focus(win, cx);
            field
        });
        win.open_alert_dialog(cx, move |dialog, _, cx| {
            let owner = owner.clone();
            let field = field.clone();
            dialog
                .confirm()
                .title(label("tab_title"))
                .button_props(commands::buttons("apply"))
                .child(
                    Input::new(&field)
                        .id("tab-name")
                        .aria_label(label("tab_title")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("tab_name_hint")),
                )
                .on_ok(move |_, _, cx| {
                    let name = field.read(cx).value().trim().to_owned();
                    let _ = owner.update(cx, |w, cx| {
                        if let Some(slot) = w.files.get_mut(&id) {
                            slot.title = (!name.is_empty()).then_some(name);
                            slot.connection_number = 1;
                            w.number_connection_tab(id);
                        }
                        cx.notify();
                    });
                    true
                })
        });
    }

    fn tab_actions(&self, id: TabId, menu: PopupMenu, cx: &Context<Self>) -> PopupMenu {
        let Some(slot) = self.files.get(&id) else {
            return menu;
        };
        let group = self.group(id);
        let peer = self
            .layout
            .neighbor(group)
            .filter(|id| self.groups.contains_key(id));
        let action = |key, f: fn(&mut Self, TabId, &mut Window, &mut Context<Self>)| {
            let owner = cx.weak_entity();
            PopupMenuItem::new(label(key)).on_click(move |_, win, cx| {
                let _ = owner.update(cx, |w, cx| {
                    if w.files.contains_key(&id) {
                        f(w, id, win, cx);
                    }
                });
            })
        };
        let mut menu = menu
            .item(
                action("tab_title", |w, id, win, cx| w.title_dialog(id, win, cx))
                    .disabled(slot.attempt.is_some()),
            )
            .item(action("tab_duplicate", |w, id, win, cx| {
                w.create_tab(id, None, win, cx)
            }))
            .item(action("tab_detach", |w, id, win, cx| {
                w.new_window(Some(id), win, cx)
            }))
            .item(action("tab_local", |w, id, win, cx| {
                w.create_tab(id, Some(w.local.clone()), win, cx);
                w.update_pane(cx, |p, cx| p.edit_path(win, cx));
            }))
            .item(action("local_terminal", |w, id, win, cx| {
                w.local_terminal_dialog(id, win, cx)
            }))
            .when(self.can_cd_here(id, cx), |menu| {
                menu.item(action("terminal_cd_here_hint", Self::cd_here))
            })
            .item(action("stream_session", |w, id, win, cx| {
                w.stream_dialog(id, win, cx)
            }))
            .item(
                action("tab_connect", |w, id, win, cx| {
                    w.connect_at(Some(id), win, cx)
                })
                .disabled(self.connecting),
            )
            .item(
                action("tab_pin", |w, id, _, cx| {
                    let tab = w.files.get_mut(&id).unwrap();
                    tab.pinned = !tab.pinned;
                    cx.notify();
                })
                .checked(slot.pinned),
            )
            .item(
                action("tab_lock", |w, id, _, cx| {
                    w.files[&id]
                        .pane
                        .update(cx, |p, cx| p.set_path_locked(!p.path_locked(), cx));
                })
                .checked(slot.pane.read(cx).path_locked()),
            )
            .item(
                action("tab_close", |w, id, win, cx| w.close_tab(id, win, cx)).disabled(
                    slot.pinned
                        || self.locked(id, cx)
                        || (self.files.len() == 1
                            && slot.session.is_none()
                            && slot.resume.is_none()
                            && slot.shell.is_none()),
                ),
            )
            .when(self.groups[&group].tabs.len() > 1, |m| {
                m.item(action("tab_close_others", |w, id, win, cx| {
                    w.close_siblings(id, false, win, cx)
                }))
                .item(
                    action("tab_close_right", |w, id, win, cx| {
                        w.close_siblings(id, true, win, cx)
                    })
                    .disabled(self.groups[&group].tabs.last() == Some(&id)),
                )
            })
            .item(
                action("tab_reopen", |w, _, win, cx| w.reopen_tab(win, cx))
                    .disabled(self.closed.is_empty()),
            );
        for (caption, target) in Self::other_windows(cx) {
            let owner = cx.weak_entity();
            menu = menu.item(PopupMenuItem::new(caption).on_click(move |_, win, cx| {
                let _ = owner.update(cx, |w, cx| {
                    w.transfer_to_window(id, &target, false, win, cx)
                });
            }));
        }
        if slot.shell.is_some() {
            let action_name = if self.locked(id, cx) {
                "terminal_unlock"
            } else {
                "terminal_lock"
            };
            menu = menu.item(action(action_name, |w, id, win, cx| {
                w.lock_dialog(id, false, win, cx)
            }));
        }
        if slot.session.as_ref().is_some_and(|s| s.has_terminal()) {
            menu = menu.item(action("server_new_terminal", |w, id, win, cx| {
                w.open_terminal(id, win, cx)
            }));
            if slot.terminal_tab {
                menu = menu.item(action("server_files", |w, id, win, cx| {
                    w.focus_files(id, win, cx)
                }));
            } else if !slot.direct_root() {
                let key = if slot.is_elevated(cx) {
                    "sudo_files_off"
                } else {
                    "sudo_files_open"
                };
                menu = menu.item(action(key, Self::toggle_sudo));
            }
        }
        if let Some(target) = peer {
            let owner = cx.weak_entity();
            menu = menu
                .separator()
                .item(
                    PopupMenuItem::new(label("tab_transfer")).on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            w.move_tab(id, target, None, Placement::Center, win, cx)
                        });
                    }),
                );
            for (key, place) in [
                ("pane_swap", Placement::Center),
                ("pane_left", Placement::Left),
                ("pane_right", Placement::Right),
                ("pane_above", Placement::Above),
                ("pane_below", Placement::Below),
            ] {
                let owner = cx.weak_entity();
                menu = menu.item(PopupMenuItem::new(label(key)).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |w, cx| w.dock_group(group, target, place, cx));
                }));
            }
        }
        menu
    }

    fn tab_text(&self, id: TabId, name: String, cx: &App) -> AnyElement {
        let slot = &self.files[&id];
        let view = div()
            .min_w_0()
            .when(self.settings.tab_bar.width != TabWidth::Title, |d| {
                d.flex_1()
            });
        // The identifying number must survive ellipsis even in a narrow tab.
        if slot.connection_number > 1
            && slot.attempt.is_none()
            && let Some(live) = &slot.session
        {
            let base = slot.title.as_ref().unwrap_or(&live.name);
            let ordinal = format!("{:02}", slot.connection_number);
            let tail = name
                .strip_prefix(&format!("{base} {ordinal}"))
                .unwrap_or("")
                .trim_start()
                .to_owned();
            return view
                .flex()
                .items_center()
                .gap_1()
                .child(div().min_w_0().truncate().child(base.clone()))
                .child(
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
                .when(!tail.is_empty(), |d| {
                    d.child(div().min_w_0().truncate().child(tail))
                })
                .into_any_element();
        }
        view.truncate().child(name).into_any_element()
    }

    fn tab_button(&self, group: PaneId, id: TabId, cx: &Context<Self>) -> AnyElement {
        let slot = &self.files[&id];
        let selected = self.groups[&group].active == id;
        let stationary = (self.groups[&group].tabs.len() == 1).then_some(group);
        let name = self.display_name(id, cx);
        let privilege = slot.privilege_marker(cx);
        let owner = cx.weak_entity();
        let icon = if self.locked(id, cx) {
            assets::IconName::Lock
        } else if slot.pinned {
            assets::IconName::Pin
        } else if slot.pane.read(cx).path_locked() {
            assets::IconName::Lock
        } else if slot.terminal_tab {
            assets::IconName::SquareTerminal
        } else {
            assets::IconName::Folder
        };
        let close = selected
            && !self.locked(id, cx)
            && !slot.pinned
            && (self.files.len() > 1
                || slot.session.is_some()
                || slot.shell.is_some()
                || slot.resume.is_some());
        div()
            .id(("tab", id))
            .test_support()
            .map(|tab| self.file_drop_target(tab, id, true, cx))
            .role(Role::Tab)
            .aria_label(if let Some(marker) = privilege {
                format!("{marker} · {name}")
            } else {
                name.clone()
            })
            .aria_selected(selected)
            .flex()
            .items_center()
            .min_w_0()
            .when(self.settings.tab_bar.width == TabWidth::Equal, |d| {
                d.flex_1()
            })
            .when(self.settings.tab_bar.width == TabWidth::Fixed, |d| {
                d.w(rems(10.))
            })
            .when(self.settings.tab_bar.width == TabWidth::Title, |d| {
                d.w_auto().min_w(rems(4.)).max_w(rems(14.))
            })
            .relative()
            .h_7()
            .gap_1()
            .px_2()
            .cursor_pointer()
            .text_xs()
            .rounded_sm()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().tab)
            .text_color(cx.theme().tab_foreground)
            .when(selected, |d| {
                d.bg(cx.theme().tab_active)
                    .text_color(cx.theme().tab_active_foreground)
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(self.active == id, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_1()
                                .right_1()
                                .h(px(2.))
                                .bg(cx.theme().primary),
                        )
                    })
            })
            .when(!selected, |d| {
                d.hover(|s| s.bg(cx.theme().button).border_color(cx.theme().input))
            })
            .tooltip(Self::tab_hint(id, cx))
            .when_some(privilege, |d, marker| {
                d.child(Self::privilege_badge(id, marker, cx))
            })
            .when(privilege.is_none(), |d| {
                d.child(Icon::new(icon).small().text_color(if self.active == id {
                    cx.theme().link
                } else {
                    cx.theme().muted_foreground
                }))
            })
            .child(self.tab_text(id, name.clone(), cx))
            .when(close, |d| {
                d.child(
                    Button::new(("tab-close", id))
                        .xsmall()
                        .ghost()
                        .icon(IconName::Close)
                        .tooltip(label("tab_close"))
                        .accessibility_label(label("tab_close"))
                        .on_click(cx.listener(move |w, _, win, cx| {
                            cx.stop_propagation();
                            w.close_tab(id, win, cx)
                        })),
                )
            })
            .on_click(cx.listener(move |w, e: &ClickEvent, win, cx| {
                if e.click_count() == 2 && !win.has_active_dialog(cx) {
                    match w.settings.tab_bar.double_click {
                        DoubleClick::None => w.select_tab(id, win, cx),
                        DoubleClick::Close => w.close_tab(id, win, cx),
                        DoubleClick::Duplicate => w.create_tab(id, None, win, cx),
                        DoubleClick::Move => w.new_window(Some(id), win, cx),
                    }
                } else {
                    w.select_tab(id, win, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |w, _, win, cx| w.close_tab(id, win, cx)),
            )
            .on_drag(Drag::Tab(id), move |drag, _, win, cx| {
                cx.stop_propagation();
                win.refresh();
                Badge::start(&name, *drag, stationary, cx)
            })
            .context_menu(move |menu, _, cx| {
                let Some(owner) = owner.upgrade() else {
                    return menu;
                };
                owner.update(cx, |w, cx| w.tab_actions(id, menu, cx))
            })
            .into_any_element()
    }

    fn strip(&self, group: PaneId, width: Pixels, cx: &Context<Self>) -> AnyElement {
        let data = &self.groups[&group];
        let id = data.active;
        let name = self.display_name(id, cx);
        let owner = cx.weak_entity();
        let drag_group = move |drag: &Drag, _: Point<Pixels>, win: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            win.refresh();
            Badge::start(&name, *drag, Some(group), cx)
        };
        let show =
            self.settings.show_tabs && (!self.settings.tab_bar.hide_single || data.tabs.len() > 1);
        let min = if self.settings.tab_bar.width == TabWidth::Fixed {
            160.
        } else {
            105.
        };
        let limit = (((f32::from(width) - 96.) / min).floor() as usize).max(1);
        let ix = data.tabs.iter().position(|&t| t == id).unwrap();
        let from = (ix / limit) * limit;
        let visible = &data.tabs[from..(from + limit).min(data.tabs.len())];
        let count = if show { visible.len() } else { 1 };
        let measured = Badge::active(group, cx).then(Rc::<RefCell<Vec<Bounds<Pixels>>>>::default);
        div()
            .when_some(measured.clone(), |d, measured| {
                d.on_children_prepainted(move |children, win, cx| {
                    // The grip spans the strip height. Its next siblings are
                    // the visible tabs, or one caption if tabs are hidden.
                    let Some(tabs) = children.get(1..=count) else {
                        return;
                    };
                    let mut bounds = measured.borrow_mut();
                    bounds.clear();
                    bounds.extend_from_slice(tabs);
                    let drag = cx.global::<DockDrag>();
                    let pointer = win.mouse_position();
                    let grip = children[0];
                    let pane = drag.pane.get();
                    if !pane.contains(&pointer)
                        || pointer.y < grip.top()
                        || pointer.y > grip.bottom()
                    {
                        return;
                    }
                    match drag.source {
                        Drag::Group(_) => drag.target.set(Some(Preview::Region(pane))),
                        Drag::Tab(_) => {
                            let x = if show { pointer.x } else { pane.right() };
                            if let Some((_, mut line)) = insertion(tabs, x) {
                                line.origin.y = grip.top();
                                line.size.height = grip.size.height;
                                drag.target.set(Some(Preview::Insertion(line)));
                            }
                        }
                    }
                })
            })
            .id(("strip", group))
            .test_support()
            .h_8()
            .w_full()
            .flex_shrink_0()
            .flex()
            .gap_1()
            .px_1()
            .items_center()
            .bg(cx.theme().tab_bar)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, _, win, cx| {
                    // Esc can cancel a drag without changing the operation source.
                    win.focus(&w.focus, cx);
                }),
            )
            .child(
                div()
                    .id(("grip", group))
                    .test_support()
                    .h_full()
                    .w_5()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_move()
                    .aria_label(label("pane_drag"))
                    .tooltip(|win, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(label("pane_drag"))
                            .build(win, cx)
                    })
                    .child(
                        Icon::new(assets::IconName::GripVertical)
                            .small()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .on_drag(Drag::Group(group), drag_group.clone()),
            )
            .when(show, |d| {
                d.children(visible.iter().map(|&id| self.tab_button(group, id, cx)))
            })
            .when(!show, |d| {
                d.when_some(self.files[&id].privilege_marker(cx), |d, marker| {
                    d.child(Self::privilege_badge(id, marker, cx))
                })
                .child(
                    div()
                        .id(("tab-hidden", id))
                        .test_support()
                        .map(|tab| self.file_drop_target(tab, id, true, cx))
                        .flex_1()
                        .flex()
                        .min_w_0()
                        .text_xs()
                        .child(self.tab_text(id, self.display_name(id, cx), cx))
                        .tooltip(Self::tab_hint(id, cx))
                        .context_menu({
                            let owner = cx.weak_entity();
                            move |menu, _, cx| {
                                let Some(owner) = owner.upgrade() else {
                                    return menu;
                                };
                                owner.update(cx, |w, cx| w.tab_actions(id, menu, cx))
                            }
                        }),
                )
            })
            .child(self.new_tab_button(id, TabTrigger::Strip, cx))
            .child(
                div()
                    .id(("pane-handle", group))
                    .h_full()
                    .when(
                        show && self.settings.tab_bar.width != TabWidth::Equal,
                        |d| d.flex_grow(1.),
                    )
                    .w_2()
                    .cursor_move()
                    .on_drag(Drag::Group(group), drag_group),
            )
            .child(
                Button::new(("tab-list", group))
                    .small()
                    .ghost()
                    .icon(IconName::ChevronDown)
                    .when(visible.len() < data.tabs.len() || !show, |b| {
                        b.label(data.tabs.len().to_string())
                    })
                    .tooltip(label("tab_menu"))
                    .accessibility_label(label("tab_menu"))
                    .dropdown_menu(move |menu, _, cx| {
                        let Some(owner) = owner.upgrade() else {
                            return menu;
                        };
                        owner.update(cx, |w, cx| {
                            let Some(current) = w.groups.get(&group) else {
                                return menu;
                            };
                            let mut menu = menu.scrollable(true);
                            for &t in &current.tabs {
                                let owner = cx.weak_entity();
                                let mut caption = w.display_name(t, cx);
                                if let Some(marker) = w.files[&t].privilege_marker(cx) {
                                    caption = format!("{marker} · {caption}");
                                }
                                menu = menu.item(
                                    PopupMenuItem::new(caption)
                                        .checked(current.active == t)
                                        .on_click(move |_, win, cx| {
                                            let _ =
                                                owner.update(cx, |w, cx| w.select_tab(t, win, cx));
                                        }),
                                );
                            }
                            w.tab_actions(id, menu.separator(), cx)
                        })
                    }),
            )
            .on_drop(cx.listener(move |w, drag: &Drag, win, cx| match *drag {
                Drag::Tab(id) => {
                    let before = measured
                        .as_ref()
                        .filter(|_| show)
                        .and_then(|tabs| insertion(&tabs.borrow(), win.mouse_position().x))
                        .and_then(|(index, _)| {
                            w.groups.get(&group)?.tabs.get(from + index).copied()
                        });
                    w.move_tab(id, group, before, Placement::Center, win, cx)
                }
                Drag::Group(from) => w.dock_group(from, group, Placement::Center, cx),
            }))
            .into_any_element()
    }

    fn drop_areas(&self, group: PaneId, cx: &Context<Self>) -> impl IntoElement + use<> {
        div().absolute().inset_0().children(
            [
                (Placement::Left, 0., 0., 0.24, 1.),
                (Placement::Right, 0.76, 0., 0.24, 1.),
                (Placement::Above, 0.24, 0., 0.52, 0.24),
                (Placement::Below, 0.24, 0.76, 0.52, 0.24),
                (Placement::Center, 0.24, 0.24, 0.52, 0.52),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (place, x, y, width, height))| {
                div()
                    .id(("dock", index))
                    .absolute()
                    .left(relative(x))
                    .top(relative(y))
                    .w(relative(width))
                    .h(relative(height))
                    .child(
                        canvas(
                            move |bounds, win, cx| {
                                if bounds.contains(&win.mouse_position()) {
                                    let drag = cx.global::<DockDrag>();
                                    let area = destination(drag.pane.get(), place);
                                    drag.target.set(Some(Preview::Region(area)));
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .size_full(),
                    )
                    .on_drop(cx.listener(move |w, drag: &Drag, win, cx| match *drag {
                        Drag::Group(from) => w.dock_group(from, group, place, cx),
                        Drag::Tab(tab) => w.move_tab(tab, group, None, place, win, cx),
                    }))
            }),
        )
    }

    pub(crate) fn layout_view(
        &self,
        layout: &Layout,
        area: Size<Pixels>,
        mut toolbar: Option<(AnyElement, Pixels)>,
        cx: &Context<Self>,
    ) -> AnyElement {
        match layout {
            Layout::Split { axis, children } => {
                let key = children[1].first();
                let id = SharedString::from(format!("split-{}-{key}", self.layout_epoch));
                let horizontal = *axis == SplitAxis::Columns;
                let group = if horizontal {
                    h_resizable(id)
                } else {
                    v_resizable(id)
                };
                let ratio = self.ratios.get(&key).copied();
                let owner = cx.weak_entity();
                group
                    .on_resize(move |state, _, cx| {
                        if let [a, b] = state.read(cx).sizes().as_slice()
                            && *a + *b > px(0.)
                        {
                            let frac = f32::from(*a) / f32::from(*a + *b);
                            let _ = owner.update(cx, |w, _| {
                                w.ratios.insert(key, frac.clamp(0.05, 0.95));
                            });
                        }
                    })
                    .children(children.iter().enumerate().map(|(ix, child)| {
                        let mut area = area;
                        let fraction = ratio.unwrap_or(0.5);
                        let share = if ix == 0 { fraction } else { 1. - fraction };
                        let span = if horizontal {
                            &mut area.width
                        } else {
                            &mut area.height
                        };
                        *span *= share;
                        let initial = *span;
                        let tools = if ix == 1 { toolbar.take() } else { None };
                        let child = if let Some((tools, width)) = tools {
                            area.width = (area.width - width).max(px(0.));
                            div()
                                .size_full()
                                .flex()
                                .child(tools)
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .h_full()
                                        .child(self.layout_view(child, area, None, cx)),
                                )
                                .into_any_element()
                        } else {
                            self.layout_view(child, area, None, cx)
                        };
                        resizable_panel()
                            .when(ix == 0 && ratio.is_some(), |panel| panel.size(initial))
                            .child(child)
                    }))
                    .into_any_element()
            }
            Layout::Pane(group) => {
                let group = *group;
                if let Some(link) = self.preview.as_ref().filter(|v| v.target == group) {
                    return div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(
                            div()
                                .px_3()
                                .h_8()
                                .flex()
                                .items_center()
                                .justify_between()
                                .bg(cx.theme().sidebar)
                                .text_xs()
                                .child(label("preview"))
                                .child(
                                    Button::new("preview-close")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Close)
                                        .tooltip(label("dismiss"))
                                        .on_click(cx.listener(|w, _, _, cx| {
                                            w.dismiss_preview();
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .min_h_0()
                                .flex_1()
                                .capture_key_down(cx.listener(|w, e: &KeyDownEvent, win, cx| {
                                    if e.keystroke.key != "escape"
                                        || e.keystroke.modifiers != Modifiers::default()
                                        || win.has_active_dialog(cx)
                                    {
                                        return;
                                    }
                                    if let Some(link) = &w.preview {
                                        if !link
                                            .pane
                                            .update(cx, |pane, cx| pane.clear_tree_filter(win, cx))
                                        {
                                            w.dismiss(win, cx);
                                        }
                                        win.prevent_default();
                                        cx.stop_propagation();
                                    }
                                }))
                                .child(
                                    FilePane::folder_preview(&self.files[&link.source].pane, cx)
                                        .unwrap_or_else(|| link.pane.clone().into_any_element()),
                                ),
                        )
                        .into_any_element();
                }
                let id = self.groups[&group].active;
                let slot = &self.files[&id];
                div()
                    .id(("pane", group))
                    .test_support()
                    .when(
                        !slot.terminal_tab && slot.attempt.is_none() && slot.resume.is_none(),
                        |d| {
                            d.on_any_mouse_down(cx.listener(
                                move |w, event: &MouseDownEvent, win, cx| {
                                    let MouseButton::Navigate(direction) = event.button else {
                                        return;
                                    };
                                    if win.has_active_dialog(cx) {
                                        return;
                                    }
                                    // Route the click to the visible tab under the pointer.
                                    cx.stop_propagation();
                                    win.prevent_default();
                                    w.activate(id, cx);
                                    win.focus(&w.focus, cx);
                                    w.update_pane(cx, |p, cx| {
                                        p.history(direction == NavigationDirection::Forward, cx)
                                    });
                                },
                            ))
                        },
                    )
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .when(Badge::active(group, cx), |d| {
                        d.relative().child(
                            canvas(
                                |bounds, _, cx| cx.global::<DockDrag>().pane.set(bounds),
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                    })
                    .when(!self.settings.tab_bar.bottom, |d| {
                        d.child(self.strip(group, area.width, cx))
                    })
                    .child(
                        div()
                            .id(("body", group))
                            .test_support()
                            .map(|body| self.file_drop_target(body, id, false, cx))
                            .when(slot.privilege_marker(cx).is_some(), |d| {
                                d.border_2().border_color(cx.theme().button_danger)
                            })
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .overflow_hidden()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |w, _, win, cx| {
                                    w.activate(id, cx);
                                    if !w.files[&id].terminal_tab && w.files[&id].attempt.is_none()
                                    {
                                        win.focus(&w.focus, cx);
                                    }
                                }),
                            )
                            .child(if let Some(attempt) = &slot.attempt {
                                attempt.clone().into_any_element()
                            } else if let Some(restore) = &slot.resume {
                                restore.view(id, cx)
                            } else if slot.terminal_tab {
                                self.terminal_tab_view(id, cx)
                            } else {
                                slot.pane.clone().into_any_element()
                            })
                            .when(Badge::active(group, cx), |d| {
                                d.child(self.drop_areas(group, cx))
                            }),
                    )
                    .when_some(
                        slot.command
                            .as_ref()
                            .filter(|_| self.command_available(id, cx)),
                        |d, cmd| d.child(self.command_bar(id, cmd, cx)),
                    )
                    .when(
                        slot.attempt.is_none()
                            && slot.session.as_ref().is_some_and(|s| s.has_terminal())
                            && !slot.terminal_tab,
                        |d| {
                            let linked = self.linked_shell(id, cx).is_some();
                            let title = label(if linked {
                                "menu_terminal"
                            } else {
                                "terminal_open_ssh"
                            });
                            let hint = label(if linked {
                                "terminal_linked_ssh"
                            } else {
                                "server_new_terminal"
                            });
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_wrap()
                                    .gap_1()
                                    .child(
                                        Button::new(("tab-terminal", id))
                                            .small()
                                            .ghost()
                                            .icon(assets::IconName::SquareTerminal)
                                            .label(title)
                                            .tooltip(format!("{hint}  Ctrl+↓"))
                                            .on_click(cx.listener(move |w, _, win, cx| {
                                                w.linked_terminal(id, win, cx);
                                            })),
                                    )
                                    .when(self.can_cd_here(id, cx), |row| {
                                        row.child(self.cd_here_button(id, cx))
                                    })
                                    .when(!slot.direct_root(), |row| {
                                        row.child(self.sudo_button(id, cx))
                                    }),
                            )
                        },
                    )
                    .when(self.settings.tab_bar.bottom, |d| {
                        d.child(self.strip(group, area.width, cx))
                    })
                    .into_any_element()
            }
        }
    }
}
