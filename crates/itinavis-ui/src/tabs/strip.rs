use super::*;
use crate::settings::{DoubleClick, TabWidth};
use gpui_kit::base::{ElementExt, Transition, TransitionState, transition};
use gpui_kit::component::{Icon, menu::ContextMenuExt};
use itinavis_plugins::{Plugin, enabled};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Copy)]
enum Drag {
    Group(PaneId),
    Tab(TabId),
}

struct Badge {
    title: String,
    #[cfg(windows)]
    placeholder: Option<placeholder::Placeholder>,
}

mod crossing;
mod equalize;
#[cfg(windows)]
mod placeholder;
mod receive;
mod scroll;
pub(super) use scroll::TabScroll;
mod surface;
use surface::TabFace;

struct LayoutFrame<'a> {
    aura: Option<&'a Arc<RenderImage>>,
    root: &'a Layout,
    extent: Entity<Cell<Option<Size<Pixels>>>>,
    ratios: Rc<RefCell<BTreeMap<PaneId, f32>>>,
    isolated: bool,
}

// Keep room for the protocol, a readable name and the close button.
const FIXED_WIDTH: f32 = 12.5;
const TAB_GAP: Pixels = px(5.);
const SLIDE_DURATION: std::time::Duration = std::time::Duration::from_millis(95);

pub(super) fn destination(mut pane: Bounds<Pixels>, place: Placement) -> Bounds<Pixels> {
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
fn insertion(tabs: &[Bounds<Pixels>], x: Pixels) -> usize {
    tabs.partition_point(|tab| tab.center().x < x)
}

struct DockDrag {
    origin: AnyWindowHandle,
    foreign: Cell<Option<(AnyWindowHandle, Bounds<Pixels>)>>,
    badge: WeakEntity<Badge>,
    source: Drag,
    moving: Vec<TabId>,
    stationary: Option<PaneId>,
    // Measure the whole pane before its child hit regions are prepainted.
    pane: Cell<Bounds<Pixels>>,
    target: Cell<Option<Bounds<Pixels>>>,
    // Keep the drop zones of the original order while neighbours make room.
    slots: RefCell<std::collections::BTreeMap<PaneId, Vec<Bounds<Pixels>>>>,
    pages: RefCell<BTreeMap<PaneId, usize>>,
    over: Cell<Option<(PaneId, usize)>>,
    slides: RefCell<std::collections::BTreeMap<TabId, TransitionState<Pixels>>>,
    receivers: RefCell<BTreeMap<PaneId, receive::Strip>>,
}
impl Global for DockDrag {}

impl DockDrag {
    // Animate visual offsets from frozen slot positions. Measuring the moving
    // tabs for hit testing would make the target oscillate under a still mouse.
    fn shifts(
        &self,
        group: PaneId,
        old: usize,
        before: usize,
        visible: &[TabId],
    ) -> Vec<(TransitionState<Pixels>, Pixels)> {
        let slots = self.slots.borrow();
        let tabs = slots
            .get(&group)
            .filter(|tabs| tabs.len() > 1 && tabs.len() == visible.len());
        let next = before
            .saturating_sub(usize::from(before > old))
            .min(visible.len() - 1);
        let mut slides = self.slides.borrow_mut();
        visible
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                let dx = tabs.map_or(px(0.), |tabs| {
                    let gap = tabs[1].left() - tabs[0].right();
                    let step = tabs[old].size.width + gap;
                    if i == old && next > old {
                        tabs[next].right() - tabs[old].right()
                    } else if i == old {
                        tabs[next].left() - tabs[old].left()
                    } else if old < i && i <= next {
                        -step
                    } else if next <= i && i < old {
                        step
                    } else {
                        px(0.)
                    }
                });
                (slides.entry(id).or_default().clone(), dx)
            })
            .collect()
    }
}

impl Badge {
    fn start(
        name: &str,
        source: Drag,
        moving: Vec<TabId>,
        stationary: Option<PaneId>,
        win: &Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let badge = cx.new(|cx| {
            let id = cx.entity_id();
            cx.on_release(move |_, cx| {
                if cx
                    .try_global::<DockDrag>()
                    .is_some_and(|d| d.badge.entity_id() == id)
                {
                    DockDrag::show_target(None, cx);
                }
            })
            .detach();
            Self {
                title: name.to_owned(),
                #[cfg(windows)]
                placeholder: None,
            }
        });
        cx.set_global(DockDrag {
            origin: win.window_handle(),
            foreign: Cell::new(None),
            badge: badge.downgrade(),
            source,
            moving,
            stationary,
            pane: Cell::default(),
            target: Cell::new(None),
            slots: RefCell::default(),
            pages: RefCell::default(),
            over: Cell::default(),
            slides: RefCell::default(),
            receivers: RefCell::default(),
        });
        badge
    }

    fn active(group: PaneId, win: &Window, cx: &App) -> bool {
        // The drag preview is retained by GPUI exactly while its gesture is active.
        // Other drags, such as a file column header, must reach their own drop targets.
        cx.has_active_drag()
            && cx.try_global::<DockDrag>().is_some_and(|drag| {
                drag.origin == win.window_handle()
                    && drag.stationary != Some(group)
                    && drag.badge.upgrade().is_some()
            })
    }
}

impl Render for Badge {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let drag = cx.global::<DockDrag>();
        let local = drag.origin == win.window_handle();
        let target = if local {
            drag.target.take()
        } else {
            drag.foreign
                .get()
                .filter(|(w, _)| *w == win.window_handle())
                .map(|(_, rect)| rect)
        };
        // Anchor to the pointer in window coordinates. GPUI measures the
        // actual caption before clamping it to the edge of the viewport.
        let pointer = win.mouse_position();
        let viewport = win.viewport_size();
        let inside = Bounds::new(Point::default(), viewport).contains(&pointer);
        let external = local && !inside && matches!(drag.source, Drag::Tab(_));
        #[cfg(windows)]
        let external = external && self.placeholder.is_none();
        let width = (viewport.width - px(16.)).clamp(px(1.), win.rem_size() * 24.);
        let above = pointer.y + px(52.) > viewport.height;
        let title = div()
            .id("tab-drag-title")
            .test_support()
            .max_w(width)
            .truncate()
            .when(drag.moving.len() <= 1, |d| d.text_ellipsis_start())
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
            .child(self.title.clone());
        div()
            .when_some(target, |d, target| {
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
            // Compositors without a desktop popup still get a compact marker
            // attached to the nearest edge of the source window.
            .when(external, |d| {
                d.child(
                    anchored()
                        .position(point(
                            pointer.x.clamp(px(0.), viewport.width),
                            pointer.y.clamp(px(0.), viewport.height),
                        ))
                        .snap_to_window_with_margin(px(5.))
                        .child(
                            div()
                                .id("tab-drag-placeholder")
                                .test_support()
                                .w(px(128.))
                                .h(px(76.))
                                .rounded_md()
                                .shadow_md()
                                .bg(cx.theme().popover.opacity(0.9))
                                .p_2()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .children([42., 100., 77., 59.].map(|w| {
                                    div()
                                        .w(px(w))
                                        .h(px(6.))
                                        .rounded_sm()
                                        .bg(cx.theme().popover_foreground.opacity(0.35))
                                })),
                        ),
                )
            })
            .when(local && inside, |d| {
                d.child(
                    anchored()
                        .position(point(
                            pointer.x + px(6.),
                            pointer.y + if above { -px(12.) } else { px(12.) },
                        ))
                        .anchor(if above {
                            Anchor::BottomLeft
                        } else {
                            Anchor::TopLeft
                        })
                        .snap_to_window_with_margin(px(5.))
                        .child(title),
                )
            })
    }
}

fn text_width(win: &Window, text: &str, size: Pixels) -> Pixels {
    let text: SharedString = text.replace(['\n', '\r'], " ").into();
    let run = win.text_style().to_run(text.len());
    win.text_system()
        .shape_line(text, size, &[run], None)
        .width
        .ceil()
        + px(1.)
}

impl Workspace {
    // Project the source strip only. The live tab, pane, focus and session
    // remain in their original group until move_tab commits the drop.
    fn departing_tab(&self, group: PaneId, win: &Window, cx: &App) -> Option<TabId> {
        if !cx.has_active_drag() {
            return None;
        }
        let drag = cx.try_global::<DockDrag>()?;
        let Drag::Tab(tab) = drag.source else {
            return None;
        };
        if drag.origin != win.window_handle()
            || drag.badge.upgrade().is_none()
            || !self.groups[&group].tabs.contains(&tab)
        {
            return None;
        }
        let elsewhere = drag.foreign.get().is_some()
            || self
                .landing(win.mouse_position(), win.viewport_size())
                .0
                .is_some_and(|to| to.group != group);
        elsewhere.then_some(tab)
    }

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
                .title(label("tabs.title"))
                .footer(commands::buttons("common.apply"))
                .child(
                    Input::new(&field)
                        .id("tab-name")
                        .aria_label(label("tabs.title")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label("tabs.name_hint")),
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
        let menu = self.selection_menu(group, id, menu, cx);
        if self.groups[&group].marked.contains(&id) && self.groups[&group].marked.len() > 1 {
            return menu;
        }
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
            .when(self.can_reconnect_tab(id, cx), |menu| {
                menu.item(action("tabs.status.reconnect", Self::reconnect_tab))
            })
            .item(
                action("tabs.title", |w, id, win, cx| w.title_dialog(id, win, cx))
                    .disabled(slot.attempt.is_some()),
            )
            .when(
                !slot.pane.read(cx).is_activity() && (slot.terminal_tab || enabled(Plugin::Files)),
                |menu| {
                    menu.item(action("tabs.duplicate", |w, id, win, cx| {
                        w.create_tab(id, None, win, cx)
                    }))
                },
            )
            .item(action("tabs.detach", |w, id, win, cx| {
                w.new_window(Some(id), win, cx)
            }))
            .when(enabled(Plugin::Files), |menu| {
                menu.item(action("tabs.local", |w, id, win, cx| {
                    w.create_tab(id, Some(w.local.clone()), win, cx);
                    w.update_pane(cx, |p, cx| p.edit_path(win, cx));
                }))
            })
            .when(enabled(Plugin::LocalTerminal), |menu| {
                menu.item(action("terminal.local.terminal", |w, id, win, cx| {
                    w.local_terminal_dialog(id, win, cx)
                }))
            })
            .when(self.can_cd_here(id, cx), |menu| {
                menu.item(action("terminal.directory.cd_here_hint", Self::cd_here))
            })
            .when(menus::Item::Stream.available(), |menu| {
                menu.item(action("stream.session", |w, id, win, cx| {
                    w.stream_dialog(id, win, cx)
                }))
            })
            .when(menus::Item::Session.available(), |menu| {
                menu.item(
                    action("tabs.connect", |w, id, win, cx| {
                        w.connect_at(Some(id), win, cx)
                    })
                    .disabled(self.connecting),
                )
            })
            .item(
                action("tabs.pin", |w, id, _, cx| {
                    let tab = w.files.get_mut(&id).unwrap();
                    tab.pinned = !tab.pinned;
                    cx.notify();
                })
                .checked(slot.pinned),
            )
            .when(
                enabled(Plugin::Files) && !slot.pane.read(cx).is_activity(),
                |menu| {
                    menu.item(
                        action("tabs.lock", |w, id, _, cx| {
                            w.files[&id]
                                .pane
                                .update(cx, |p, cx| p.set_path_locked(!p.path_locked(), cx));
                        })
                        .checked(slot.pane.read(cx).path_locked()),
                    )
                },
            )
            .item(
                action("tabs.close", |w, id, win, cx| {
                    w.close_tab_selection(id, win, cx)
                })
                .disabled(slot.pinned || self.locked(id, cx)),
            )
            .when(self.groups[&group].tabs.len() > 1, |m| {
                m.item(action("tabs.close_others", |w, id, win, cx| {
                    w.close_siblings(id, false, win, cx)
                }))
                .item(
                    action("tabs.close_right", |w, id, win, cx| {
                        w.close_siblings(id, true, win, cx)
                    })
                    .disabled(self.groups[&group].tabs.last() == Some(&id)),
                )
            })
            .when(enabled(Plugin::Files), |menu| {
                menu.item(
                    action("tabs.reopen", |w, _, win, cx| w.reopen_tab(win, cx))
                        .disabled(self.closed.is_empty()),
                )
            });
        for (caption, target) in Self::other_windows(cx) {
            let owner = cx.weak_entity();
            menu = menu.item(PopupMenuItem::new(caption).on_click(move |_, win, cx| {
                let _ = owner.update(cx, |w, cx| w.transfer_to_window(id, &target, None, win, cx));
            }));
        }
        if slot.shell.is_some() {
            let action_name = if self.locked(id, cx) {
                "terminal.lock.unlock"
            } else {
                "terminal.lock.action"
            };
            menu = menu.item(action(action_name, |w, id, win, cx| {
                w.lock_dialog(id, false, win, cx)
            }));
        }
        if let Some(session) = slot.session.as_ref().filter(|s| s.has_ssh_transport()) {
            if session.has_terminal() {
                menu = menu.item(action("server.open.new_terminal", |w, id, win, cx| {
                    w.open_terminal(id, win, cx)
                }));
            }
            if slot.terminal_tab && enabled(Plugin::Sftp) {
                menu = menu.item(action("server.layout.files", |w, id, win, cx| {
                    w.focus_files(id, win, cx)
                }));
            } else if !slot.terminal_tab && enabled(Plugin::Sftp) && !slot.direct_root() {
                let key = if slot.is_elevated(cx) {
                    "sudo.files_off"
                } else {
                    "sudo.files_open"
                };
                menu = menu.item(action(key, Self::toggle_sudo));
            }
        }
        if let Some(target) = peer {
            let owner = cx.weak_entity();
            menu = menu
                .separator()
                .item(
                    PopupMenuItem::new(label("tabs.transfer")).on_click(move |_, win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            w.move_tab(id, target, None, Placement::Center, win, cx)
                        });
                    }),
                );
            for (key, place) in [
                ("pane.swap", Placement::Center),
                ("pane.left", Placement::Left),
                ("pane.right", Placement::Right),
                ("pane.above", Placement::Above),
                ("pane.below", Placement::Below),
            ] {
                let owner = cx.weak_entity();
                menu = menu.item(PopupMenuItem::new(label(key)).on_click(move |_, _, cx| {
                    let _ = owner.update(cx, |w, cx| w.dock_group(group, target, place, cx));
                }));
            }
        }
        menu
    }

    fn tab_text(&self, id: TabId, name: String, win: &Window) -> AnyElement {
        let slot = &self.files[&id];
        let view = div()
            .min_w_0()
            .when(self.settings.tab_bar.width != TabWidth::Title, |d| {
                d.flex_1()
            });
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

    fn tab_button(
        &self,
        group: PaneId,
        id: TabId,
        face: TabFace,
        fitted: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let slot = &self.files[&id];
        let TabFace {
            width,
            slot_width,
            compact,
            preview,
            marked,
            selected,
            focused,
            dx,
            lift,
        } = face;
        let margin = rems(0.5 - lift * 0.25);
        // The hover outline gives way to the active tab's focus stripe.
        let outline = (lift / lift::HOVER_LIFT).min((1. - lift) / (1. - lift::HOVER_LIFT));
        let stationary = (self.groups[&group].tabs.len() == 1).then_some(group);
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
        let reconnect = if batch {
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
        let tab = div()
            .id(if preview && marked {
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
            .h(rems(2. + lift * 0.25))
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
            .when(fitted, |d| {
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
                    .when(focused, |d| {
                        d.child(
                            div()
                                .absolute()
                                .when(self.settings.tab_bar.bottom, |d| d.bottom_0())
                                .when(!self.settings.tab_bar.bottom, |d| d.top_0())
                                .left_2()
                                .right_2()
                                .rounded_full()
                                .h(px(2.))
                                .bg(cx.theme().primary),
                        )
                    })
            })
            .when(marked, |d| {
                d.bg(cx.theme().link.opacity(0.18))
                    .border_color(cx.theme().link)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!preview, |d| lift::Lifts::track(d, group, id, cx))
            .active(|s| s.border_color(cx.theme().primary))
            .when_some(privilege, |d, marker| {
                d.child(Self::privilege_badge(id, marker, cx))
            })
            .when(reconnect, |d| {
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
                    && !reconnect
                    && (marked
                        || !compact
                        || badge.is_none()
                        || slot.pinned
                        || self.locked(id, cx)),
                |d| {
                    if marked && !slot.pinned && !self.locked(id, cx) {
                        return d.child(
                            Icon::new(IconName::Check)
                                .small()
                                .text_color(cx.theme().link),
                        );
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
            .when_some(badge, |d, b| d.child(b.strip_badge(id, compact, cx)))
            .child(self.tab_text(id, name.clone(), win));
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
                    if let Some(data) = w.groups.get_mut(&group).filter(|g| g.tabs.contains(&id)) {
                        data.mark(id, modifiers);
                        cx.notify();
                    }
                } else if e.click_count() == 2 && !win.has_active_dialog(cx) {
                    match w.settings.tab_bar.double_click {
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
            .on_drag(Drag::Tab(id), {
                let drag_owner = owner.clone();
                move |drag, _, win, cx| {
                    let Some(workspace) = drag_owner.upgrade() else {
                        return Badge::start(&name, *drag, vec![id], stationary, win, cx);
                    };
                    let w = workspace.read(cx);
                    let moving = w
                        .groups
                        .get(&group)
                        .map_or_else(|| vec![id], |g| g.moving(id));
                    let title = if moving.len() > 1 {
                        let names = moving
                            .iter()
                            .take(3)
                            .map(|&t| w.display_name(t, cx))
                            .collect::<Vec<_>>()
                            .join(" · ");
                        format!(
                            "{} · {names}{}",
                            moving.len(),
                            if moving.len() > 3 { " …" } else { "" }
                        )
                    } else {
                        name.clone()
                    };
                    cx.stop_propagation();
                    win.refresh();
                    Badge::start(&title, *drag, moving, stationary, win, cx)
                }
            })
            .context_menu(move |menu, _, cx| {
                let Some(owner) = owner.upgrade() else {
                    return menu;
                };
                owner.update(cx, |w, cx| w.tab_actions(id, menu, cx))
            })
            .into_any_element()
    }

    fn strip(
        &self,
        group: PaneId,
        width: Pixels,
        aura: Option<&Arc<RenderImage>>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let data = &self.groups[&group];
        let id = data.active;
        let name = self.display_name(id, cx);
        let owner = cx.weak_entity();
        let drag_group = move |drag: &Drag, _: Point<Pixels>, win: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            win.refresh();
            Badge::start(&name, *drag, Vec::new(), Some(group), win, cx)
        };
        let departure = self.departing_tab(group, win, cx);
        let drag = Badge::active(group, win, cx).then(|| cx.global::<DockDrag>());
        let batch = drag.filter(|d| d.moving.len() > 1);
        let first_slot = batch.and_then(|d| d.pages.borrow().get(&group).copied());
        let insertion_preview = batch.and_then(|drag| {
            let Drag::Tab(tab) = drag.source else {
                return None;
            };
            let (target, slot) = drag.over.get()?;
            if target != group
                || departure.is_some()
                || !drag.moving.iter().all(|id| self.files.contains_key(id))
            {
                return None;
            }
            let before = data.tabs.get(slot).copied();
            let mut view = Group::new(tab);
            view.tabs = data.inserted(&drag.moving, before);
            view.set_marks(&drag.moving, tab);
            view.scroll = data.scroll.preview();
            Some(view)
        });
        let previewing = insertion_preview.is_some();
        let projected = insertion_preview.or_else(|| {
            departure.map(|tab| {
                let mut view = Group {
                    active: id,
                    tabs: data.tabs.clone(),
                    scroll: data.scroll.preview(),
                    marked: Default::default(),
                    anchor: None,
                    lifts: Default::default(),
                };
                for id in data.moving(tab) {
                    view.remove(id);
                }
                view
            })
        });
        let view = projected.as_ref().unwrap_or(data);
        let shown_tabs = &view.tabs;
        let selected_id = view.active;
        // Keep the source and its tools reachable on the same strip even
        // when the user normally hides file tabs.
        let has_tools = shown_tabs
            .iter()
            .any(|id| self.files[id].pane.read(cx).is_activity());
        let show = (self.settings.show_tabs
            && (!self.settings.tab_bar.hide_single || shown_tabs.len() > 1))
            || has_tools;
        let rem = win.rem_size();
        let min = if self.settings.tab_bar.width == TabWidth::Fixed {
            FIXED_WIDTH
        } else if shown_tabs
            .iter()
            .any(|id| self.files[id].connection_number > 1)
        {
            // The ordinal is never truncated, even next to a long remote path.
            8.5
        } else {
            6.75
        };
        // Leave space for the grip, new tab button and overflow menu.
        let tools = if view.marked.is_empty() { 7. } else { 10. };
        let room = (width - rem * tools).max(px(0.));
        let limit =
            ((room / (rem * min + TAB_GAP)).floor() as usize).max(if has_tools { 2 } else { 1 });
        let ix = shown_tabs
            .iter()
            .position(|&t| t == selected_id)
            .unwrap_or_default();
        // Scroll only as far as necessary, never to a new page containing
        // only the last tab. Keep a nearby origin in view after a selection.
        let origin = self.files[&selected_id]
            .pane
            .read(cx)
            .activity_origin(cx)
            .and_then(|origin| {
                shown_tabs
                    .iter()
                    .position(|t| self.files[t].pane.entity_id() == origin)
            })
            .filter(|&source| source.abs_diff(ix) < limit)
            .unwrap_or(ix);
        let parent = self.files[shown_tabs.get(origin).unwrap_or(&selected_id)]
            .pane
            .entity_id();
        let mut end = ix.max(origin) + 1;
        // Opening a tool inserts it on the right of its source. Leave room
        // for the previous tools pushed to the right by that insertion.
        while end - ix.min(origin) < limit
            && shown_tabs
                .get(end)
                .is_some_and(|id| self.files[id].pane.read(cx).activity_origin(cx) == Some(parent))
        {
            end += 1;
        }
        let mut first = ix.min(origin);
        if view.marked.contains(&selected_id)
            && let Some(left) = shown_tabs.iter().position(|t| view.marked.contains(t))
            && let Some(right) = shown_tabs.iter().rposition(|t| view.marked.contains(t))
            && right.max(end - 1) - left.min(first) < limit
        {
            first = first.min(left);
            end = end.max(right + 1);
        }
        let overflowing = show && shown_tabs.len() > limit;
        let (scroll, from, leading) = view.scroll.page(
            shown_tabs.len(),
            limit,
            room,
            self.settings.tab_bar.width == TabWidth::Fixed,
            first..end,
            rem,
        );
        let original_from = first_slot.unwrap_or(from);
        let slots = ((leading + scroll.room) / scroll.stride).ceil().max(1.) as usize;
        let visible = &shown_tabs[from..(from + slots).min(shown_tabs.len())];
        let count = if show { visible.len() } else { 1 };
        let measured =
            Badge::active(group, win, cx).then(Rc::<RefCell<Vec<Bounds<Pixels>>>>::default);
        let mut order = visible.to_vec();
        let mut incoming = None;
        let mut receiver = None;
        let mut shifts = vec![px(0.); visible.len()];
        if departure.is_some() {
            if show {
                receiver = receive::departure(group, visible, &self.window_areas, win, cx);
            }
        } else if show && measured.is_some() && batch.is_none() {
            let drag = cx.global::<DockDrag>();
            if let Drag::Tab(tab) = drag.source
                && self.files.contains_key(&tab)
            {
                let over = drag
                    .over
                    .get()
                    .filter(|(id, _)| *id == group)
                    .map(|(_, i)| i.min(visible.len()));
                if let Some(old) = visible.iter().position(|&id| id == tab) {
                    drag.receivers.borrow_mut().remove(&group);
                    let targets = drag.shifts(group, old, over.unwrap_or(old), visible);
                    for (dx, (state, target)) in shifts.iter_mut().zip(targets) {
                        let policy = Transition::new(SLIDE_DURATION);
                        *dx = state.sample(target, policy, win, cx).value;
                    }
                } else {
                    if let Some(index) = over {
                        order.insert(index, tab);
                        incoming = Some(tab);
                    }
                    receiver = receive::frame(group, count, over, win, cx);
                }
            }
        }
        let target = cx
            .try_global::<DockDrag>()
            .filter(|drag| {
                drag.origin == win.window_handle()
                    && cx.has_active_drag()
                    && drag.badge.upgrade().is_some()
            })
            .and_then(|drag| drag.over.get());
        let focused = target.map_or(self.active == id, |(dest, _)| dest == group);
        if departure.is_some() {
            // This temporary selection must not animate the real active tab
            // from a recessed state when the gesture ends (including Escape).
            data.lifts.take();
        }
        let mut lifts = view.lifts.borrow_mut().sample(
            if show { &order } else { &[] },
            selected_id,
            incoming,
            win,
            cx,
        );
        for (&tab, lift) in order.iter().zip(&mut lifts) {
            if view.marked.contains(&tab) {
                *lift = 1.;
            }
        }
        let mut tabs = Vec::new();
        if show {
            let compact = room < (rem * 10. + TAB_GAP) * order.len() as f32;
            let width = match self.settings.tab_bar.width {
                TabWidth::Fixed => rem * FIXED_WIDTH,
                TabWidth::Title => rem * 16.,
                // Equal widths stop growing once the longest visible title fits.
                TabWidth::Equal => order
                    .iter()
                    .map(|&id| {
                        let slot = &self.files[&id];
                        let tag = slot
                            .tab_badge(cx)
                            .map_or(px(0.), |b| text_width(win, b.tag, rem * 0.625) + rem);
                        let extra =
                            if slot.privilege_marker(cx).is_some() || slot.connection_number > 1 {
                                rem
                            } else {
                                px(0.)
                            };
                        text_width(win, &self.display_name(id, cx), rem * 0.75)
                            + tag
                            + rem * 4.75
                            + extra
                    })
                    .fold(rem * 6., Pixels::max),
            };
            for (index, &tab) in order.iter().enumerate() {
                let preview = incoming == Some(tab) || (previewing && !data.tabs.contains(&tab));
                let selected = incoming.unwrap_or(selected_id) == tab;
                let face = TabFace {
                    width,
                    slot_width: overflowing.then(|| (scroll.stride - TAB_GAP).max(px(1.))),
                    compact,
                    dx: shifts.get(index).copied().unwrap_or_default() - leading,
                    preview,
                    marked: view.marked.contains(&tab),
                    selected,
                    focused: focused && selected,
                    lift: lifts[index],
                };
                let button = self.tab_button(group, tab, face, false, win, cx);
                tabs.push(
                    if let Some(receiver) = receiver.as_ref().filter(|r| r.progress < 1.) {
                        receiver.tab(
                            index,
                            button,
                            self.tab_button(group, tab, face, true, win, cx),
                        )
                    } else {
                        button
                    },
                );
            }
        }
        let geometry = Rc::<RefCell<Vec<Bounds<Pixels>>>>::default();
        let clip = Rc::new(Cell::new(None));
        let viewport = clip.clone();
        let slot_bounds = Rc::<RefCell<Vec<Bounds<Pixels>>>>::default();
        let measured_slots = slot_bounds.clone();
        let surface = surface::layer(
            geometry.clone(),
            clip.clone(),
            lifts,
            self.settings.tab_bar.bottom,
            aura.cloned(),
        );
        let drop_slots = measured.clone();
        let areas = self.window_areas.clone();
        let strip = div()
            .on_children_prepainted(move |mut children, win, cx| {
                // The clipped row replaces the individual faces in the parent flex layout.
                if overflowing {
                    children.splice(2..3, measured_slots.take());
                }
                // The background canvas and the grip precede the tab faces.
                // Paint the live bounds, but hit test the original slots.
                if let Some(receiver) = &receiver {
                    receiver.apply(&mut children[2..2 + order.len()]);
                }
                geometry.replace(children);
                if departure.is_some() {
                    // Keep the original hit slots for a return to the source strip.
                    let drag = cx.global::<DockDrag>();
                    if drag.over.get().is_some_and(|(id, _)| id == group) {
                        drag.over.set(None);
                        win.request_animation_frame();
                    }
                    return;
                }
                if drop_slots.is_none() {
                    let bounds = geometry.borrow();
                    areas.strip(
                        group,
                        if show { &order } else { &[] },
                        bounds.get(2..2 + count).unwrap_or_default(), clip.get(),
                    );
                }
                let Some(measured) = &drop_slots else { return };
                let children = geometry.borrow();
                let Some(tabs) = children.get(2..2 + count) else {
                    return;
                };
                let drag = cx.global::<DockDrag>();
                if !previewing && matches!(drag.source, Drag::Tab(t) if incoming.is_none() && order.contains(&t)) {
                    // Track the painted offsets separately from the fixed hit zones.
                    areas.strip(group, &order, tabs, clip.get());
                }
                let mut slots = drag.slots.borrow_mut();
                drag.pages.borrow_mut().entry(group).or_insert(from);
                let tabs = slots.entry(group).or_insert_with(|| tabs.to_vec());
                // Slide by full face widths, but split only the visible part
                // of a clipped tab into before/after drop zones.
                let mut hits = measured.borrow_mut();
                hits.clone_from(tabs);
                if let Some(viewport) = clip.get() {
                    for hit in hits.iter_mut() { *hit = hit.intersect(&viewport); }
                }
                let pointer = win.mouse_position();
                let grip = children[1];
                let pane = drag.pane.get();
                if !pane.contains(&pointer) || pointer.y < grip.top() || pointer.y > grip.bottom() {
                    if drag.over.get().is_some_and(|(id, _)| id == group) {
                        drag.over.set(None);
                        win.request_animation_frame();
                    }
                    return;
                }
                match drag.source {
                    Drag::Group(_) => drag.target.set(Some(pane)),
                    Drag::Tab(_) => {
                        let x = if show { pointer.x } else { pane.right() };
                        let index = insertion(&hits, x);
                        let next = Some((group, if drag.moving.len() > 1 { original_from + index } else { index }));
                        if drag.over.replace(next) != next {
                            win.request_animation_frame();
                        }
                    }
                }
            })
            .id(("strip", group))
            .test_support()
            .relative()
            .h_10()
            .w_full()
            .flex_shrink_0()
            .flex()
            .gap(TAB_GAP)
            .px_1()
            .items_center()
            .bg(cx.theme().tab_bar.opacity(0.76))
            .child(surface)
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
                    .aria_label(label("pane.drag"))
                    .tooltip(|win, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(label("pane.drag"))
                            .build(win, cx)
                    })
                    .child(
                        Icon::new(assets::IconName::GripVertical)
                            .small()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .on_drag(Drag::Group(group), drag_group.clone()),
            )
            .map(|strip| {
                if overflowing {
                    strip.child(div()
                        .on_children_prepainted(move |mut slots, _, _| {
                            // Exclude the viewport measurement and edge shadow canvases.
                            slots.remove(0);
                            slots.pop();
                            slot_bounds.replace(slots);
                        })
                        .id(("tab-content", group)).test_support()
                        .relative().h_full().w(scroll.room).flex_none().flex().gap(TAB_GAP).items_center().overflow_hidden()
                        .on_prepaint(move |bounds, _, _| viewport.set(Some(bounds)))
                        .children(tabs)
                        .child(itinavis_ui_components::strip::strip_shadows(scroll.clone())))
                } else {
                    strip.children(tabs)
                }
            })
            .when(!show && !shown_tabs.is_empty(), |d| {
                let id = selected_id;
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
                        .items_center()
                        .gap_1()
                        .min_w_0()
                        .text_xs()
                        .when_some(self.files[&id].tab_badge(cx), |d, b| {
                            let d = if b.terminal {
                                d.child(Icon::new(assets::IconName::SquareTerminal).small())
                            } else {
                                d.child(self.files[&id].pane.read(cx).current_folder_icon())
                            };
                            d.child(b.view(id, cx))
                        })
                        .child(self.tab_text(id, self.display_name(id, cx), win))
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
            .when(!view.marked.is_empty(), |d| d.child(
                Button::new(("clear-tab-selection", group))
                    .xsmall()
                    .ghost()
                    .icon(IconName::Close)
                    .label(view.marked.len().to_string())
                    .tooltip(label("tabs.clear_selection"))
                    .accessibility_label(label("tabs.clear_selection"))
                    .on_click(cx.listener(move |w, _, _, cx| w.clear_tab_marks(group, cx)))
            ))
            .child(self.new_tab_button(id, TabTrigger::Strip, cx))
            .child(
                div()
                    .id(("pane-handle", group))
                    .h_full()
                    .when(
                        show && self.settings.tab_bar.width == TabWidth::Equal,
                        |d| d.ml_auto(),
                    )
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
                    .when(overflowing || !show, |b| {
                        b.label(shown_tabs.len().to_string())
                    })
                    .tooltip(label("tabs.menu"))
                    .accessibility_label(label("tabs.menu"))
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
                                                owner.update(cx, |w, cx| w.select_single_tab(t, win, cx));
                                        }),
                                );
                            }
                            let subject = current.tabs.iter().copied()
                                .find(|t| current.marked.contains(t)).unwrap_or(id);
                            w.tab_actions(subject, menu.separator(), cx)
                        })
                    }),
            )
            .on_drop(cx.listener(move |w, drag: &Drag, win, cx| match *drag {
                // A release can reach the source before its first frame back.
                // The projected strip has no valid insertion slots yet.
                Drag::Tab(id) if departure == Some(id) => {}
                Drag::Tab(id) => {
                    let before = measured
                        .as_ref()
                        .filter(|_| show)
                        .map(|tabs| insertion(&tabs.borrow(), win.mouse_position().x))
                        .and_then(|index| w.groups.get(&group)?.tabs.get(original_from + index).copied());
                    w.move_tab(id, group, before, Placement::Center, win, cx)
                }
                Drag::Group(from) => w.dock_group(from, group, Placement::Center, cx),
            }))
            .into_any_element();
        if show {
            scroll.wrap(group, strip, self.settings.tab_bar.bottom, cx)
        } else {
            strip
        }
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
                                    drag.target.set(Some(area));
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
        toolbar: Option<(AnyElement, Pixels)>,
        aura: Option<&Arc<RenderImage>>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The viewport estimate excludes neither all toolbars nor all optional
        // panels. Use the actual split bounds when rebuilding after a reset.
        let extent = win.use_keyed_state("workspace-split-extent", cx, |_, _| Cell::new(None));
        if matches!(layout, Layout::Pane(_)) {
            extent.read(cx).set(None);
        }
        let area = extent.read(cx).get().unwrap_or(area);
        let frame = LayoutFrame {
            aura,
            root: layout,
            extent,
            ratios: Rc::default(),
            isolated: self.solo || self.active_pane(cx).activity_expanded(cx),
        };
        self.layout_branch(layout, area, toolbar, &frame, win, cx)
    }

    fn layout_branch(
        &self,
        layout: &Layout,
        area: Size<Pixels>,
        mut toolbar: Option<(AnyElement, Pixels)>,
        frame: &LayoutFrame<'_>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let aura = frame.aura;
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
                let edge = Rc::new(Cell::new(None));
                let measured = edge.clone();
                let owner = cx.weak_entity();
                let panels = group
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
                        let child =
                            if let Some((tools, width)) = tools {
                                area.width = (area.width - width).max(px(0.));
                                div()
                                    .size_full()
                                    .flex()
                                    .child(tools)
                                    .child(div().min_w_0().flex_1().h_full().child(
                                        self.layout_branch(child, area, None, frame, win, cx),
                                    ))
                                    .into_any_element()
                            } else {
                                self.layout_branch(child, area, None, frame, win, cx)
                            };
                        let child = if ix == 1 {
                            let measured = measured.clone();
                            div()
                                .id(("split-second", key))
                                .test_support()
                                .size_full()
                                .on_prepaint(move |bounds, _, _| {
                                    measured.set(Some(if horizontal {
                                        bounds.left()
                                    } else {
                                        bounds.top()
                                    }));
                                })
                                .child(child)
                                .into_any_element()
                        } else {
                            child
                        };
                        resizable_panel()
                            .when(
                                ix == 0 && ratio.is_some_and(|r| (r - 0.5).abs() > f32::EPSILON),
                                |panel| panel.size(initial),
                            )
                            .child(child)
                    }));
                // The native handle occludes its parent. Install a normal (non-blocking)
                // hitbox just over the seam after the panels have prepainted. Dragging
                // still reaches the handle and later popups retain priority.
                let workspace = cx.weak_entity();
                let outer = std::ptr::eq(frame.root, layout).then(|| frame.extent.clone());
                let measured_ratios = frame.ratios.clone();
                let current = frame.ratios.clone();
                let isolated = frame.isolated;
                let reset = canvas(
                    move |mut bounds, win, cx| {
                        if let Some(extent) = outer {
                            extent.read(cx).set(Some(bounds.size));
                        }
                        let coord = edge.get()?;
                        let (offset, span) = if horizontal {
                            (coord - bounds.left(), bounds.size.width)
                        } else {
                            (coord - bounds.top(), bounds.size.height)
                        };
                        if span > px(0.) {
                            let ratio = f32::from(offset) / f32::from(span);
                            measured_ratios
                                .borrow_mut()
                                .insert(key, ratio.clamp(0.05, 0.95));
                        }
                        if horizontal {
                            bounds.origin.x = coord - px(4.);
                            bounds.size.width = px(9.);
                        } else {
                            bounds.origin.y = coord - px(4.);
                            bounds.size.height = px(9.);
                        }
                        Some(win.insert_hitbox(bounds, HitboxBehavior::Normal))
                    },
                    move |_, hit, win, _| {
                        let Some(hit) = hit else {
                            return;
                        };
                        win.on_mouse_event(move |event: &MouseDownEvent, phase, win, cx| {
                            if phase.capture()
                                && event.button == MouseButton::Left
                                && event.click_count == 2
                                && hit.is_hovered_at(event.position, win)
                            {
                                let _ = workspace.update(cx, |w, cx| {
                                    if isolated {
                                        // The temporary viewer seam can be the reverse
                                        // of a split in the hidden workspace.
                                        w.ratios.insert(key, 0.5);
                                    } else {
                                        w.ratios.extend(current.borrow().iter());
                                        equalize::adjacent(&w.layout, key, &mut w.ratios);
                                    }
                                    w.layout_epoch += 1;
                                    cx.notify();
                                });
                                win.prevent_default();
                                cx.stop_propagation();
                            }
                        });
                    },
                )
                .absolute()
                .inset_0()
                .size_full();
                div()
                    .relative()
                    .size_full()
                    .id(("workspace-split", key))
                    .test_support()
                    .child(panels)
                    .child(reset)
                    .into_any_element()
            }
            Layout::Pane(group) => {
                let group = *group;
                if let Some(link) = self.preview.as_ref().filter(|v| v.target == group) {
                    if link.editing
                        && let Some(editor) = &self.editor
                    {
                        return editor.clone().into_any_element();
                    }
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
                                .child(div().flex_1().child(label("common.preview")))
                                .when(self.editor.is_some(), |d| {
                                    d.child(
                                        Button::new("preview-documents")
                                            .small()
                                            .ghost()
                                            .label(label("editor.resume"))
                                            .on_click(
                                                cx.listener(|w, _, _, cx| w.show_documents(cx)),
                                            ),
                                    )
                                })
                                .when(
                                    link.source == self.active
                                        && link.pane.read(cx).can_edit()
                                        && itinavis_plugins::enabled(
                                            itinavis_plugins::Plugin::Editor,
                                        ),
                                    |d| {
                                        d.child(
                                            Button::new("preview-edit")
                                                .small()
                                                .label(label("common.edit"))
                                                .on_click(cx.listener(|w, _, win, cx| {
                                                    w.edit_document(false, win, cx)
                                                })),
                                        )
                                    },
                                )
                                .child(
                                    Button::new("preview-close")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Close)
                                        .tooltip(label("common.dismiss"))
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
                let areas = self.window_areas.clone();
                let dragging = Badge::active(group, win, cx);
                // Split ratios are committed on mouse-up. The actual pane width
                // already reflects the live divider, sidebar and toolbar layout.
                let owner = cx.entity();
                let strip = || {
                    let owner = owner.clone();
                    let aura = aura.cloned();
                    container_query(move |size, win, cx| {
                        owner.update(cx, |w, cx| {
                            w.strip(group, size.width, aura.as_ref(), win, cx)
                        })
                    })
                    .h_10()
                    .flex_none()
                };
                div()
                    .id(("pane", group))
                    .test_support()
                    .when(
                        !slot.terminal_tab
                            && slot.attempt.is_none()
                            && slot.resume.is_none()
                            && !slot.pane.read(cx).is_activity(),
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
                    .relative()
                    .child(
                        canvas(
                            move |bounds, _, cx| {
                                areas.pane(group, bounds);
                                if dragging {
                                    cx.global::<DockDrag>().pane.set(bounds);
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .when(!self.settings.tab_bar.bottom, |d| d.child(strip()))
                    .child(
                        div()
                            .id(("body", group))
                            .test_support()
                            .when(slot.pane.read(cx).is_analysis(), |body| {
                                body.key_context(WORKSPACE_CONTEXT)
                            })
                            .when(slot.pane.read(cx).is_search(), |body| {
                                body.key_context(SEARCH_CONTEXT)
                            })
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
                                    if w.files[&id].pane.read(cx).is_analysis() {
                                        w.files[&id]
                                            .pane
                                            .update(cx, |p, cx| p.focus_activity(win, cx));
                                    } else if !w.files[&id].pane.read(cx).is_activity()
                                        && !w.files[&id].terminal_tab
                                        && w.files[&id].attempt.is_none()
                                    {
                                        win.focus(&w.focus, cx);
                                    }
                                }),
                            )
                            .child(if let Some(attempt) = &slot.attempt {
                                attempt.clone().into_any_element()
                            } else if let Some(restore) = &slot.resume {
                                restore.view(id, slot.resume_state.get(), cx)
                            } else if slot.terminal_tab {
                                self.terminal_tab_view(id, cx)
                            } else {
                                slot.pane.clone().into_any_element()
                            })
                            .when(dragging, |d| d.child(self.drop_areas(group, cx)))
                            .when(self.transfers.highlight == Some(id), |d| {
                                d.child(
                                    div()
                                        .id("transfer-target-highlight")
                                        .test_support()
                                        .absolute()
                                        .inset_0()
                                        .border_2()
                                        .border_color(cx.theme().primary)
                                        .bg(cx.theme().primary.opacity(0.08)),
                                )
                            }),
                    )
                    .when(self.settings.tab_bar.bottom, |d| d.child(strip()))
                    .into_any_element()
            }
        }
    }
}
