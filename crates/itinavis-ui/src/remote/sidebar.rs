use super::*;
use gpui_kit::component::{
    Icon,
    resizable::{HandleEdge, resize_handle},
    tooltip::Tooltip,
};
use itinavis_ui_components::ButtonCustomVariant;
use serde::{Deserialize, Serialize};

pub(super) mod plugins;
#[cfg(test)]
mod tests;

const MIN_WIDTH: u8 = 14;
const DEFAULT_WIDTH: u8 = 18;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ServerView {
    pub visible: bool,
    pub pinned: bool,
    pub commands_visible: bool,
    pub commands_pinned: bool,
    pub(super) right: bool,
    // Keep the whole rems readable by older workspaces. The fractional
    // byte allows pixel-precise drags and follows the current UI scale.
    pub(super) width: u8,
    width_fraction: u8,
}

impl Default for ServerView {
    fn default() -> Self {
        Self {
            visible: false,
            pinned: false,
            commands_visible: false,
            commands_pinned: false,
            right: false,
            width: DEFAULT_WIDTH,
            width_fraction: 0,
        }
    }
}

/// Keep a single readable line on the narrow rail, including at non-integer DPI.
fn rail_button(
    id: impl Into<ElementId>,
    title: String,
    icon: Icon,
    active: bool,
    win: &Window,
    cx: &App,
) -> Button {
    let scale = win.scale_factor();
    let font_size = (win.rem_size() * 0.8125 * scale).round() / scale;
    let text: SharedString = title.clone().into();
    let run = win.text_style().to_run(text.len());
    let line =
        win.text_system()
            .shape_line(text.clone(), font_size, std::slice::from_ref(&run), None);
    // The label runs along the vertical axis. Account for the icon, gap,
    // both end insets and fractional glyph bounds before laying out the rail.
    let inset = win.rem_size() * 2.;
    let extent = line.width.ceil();
    let height = extent + inset;
    let minimum = extent * 0.85 + inset;
    let label = canvas(
        |_, _, _| (),
        move |bounds, _, win, cx| {
            let available = (bounds.size.height - px(2.)).max(px(1.));
            let line = if available < extent {
                win.text_system().shape_line(
                    text,
                    (font_size * (available / extent) * scale).floor() / scale,
                    &[run],
                    None,
                )
            } else {
                line
            };
            // Start the horizontal run on the pixel grid, then rotate its
            // rasterized glyphs exactly once. Rotating around a fractional
            // centre resamples the strokes and blurs alternating labels.
            let center = bounds.center();
            let height = bounds.size.width;
            let origin = bounds.origin.map(|v| (v * scale).round() / scale);
            let turn = TransformationMatrix {
                rotation_scale: [[0., 1.], [-1., 0.]],
                translation: [
                    f32::from((center.x - origin.y - height / 2.) * scale).round(),
                    f32::from((center.y + origin.x + line.width / 2.) * scale).round(),
                ],
            };
            let _ = line.paint_transformed(origin, height, TextAlign::Left, None, turn, win, cx);
        },
    )
    .w_full()
    .flex_1()
    .min_h_0();
    // The rail itself is close to the usual ghost hover colour. Tint its
    // actual surface so the change stays visible in both themes.
    let ink = cx.theme().sidebar_foreground;
    let variant = ButtonCustomVariant::new(cx)
        .foreground(ink)
        .hover(ink.opacity(0.09))
        .active(ink.opacity(0.17));
    Button::new(id)
        .occlude()
        .small()
        .compact()
        .custom(variant)
        .selected(active)
        .toggled(active)
        .accessibility_label(title.clone())
        .tooltip(title)
        .w(rems(1.75))
        .h(height)
        .flex_shrink_1()
        .min_h(minimum)
        .px_0()
        .py_0p5()
        .child(
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .child(icon.small().flex_shrink_0())
                .child(label),
        )
}

struct ResizeServerList;

struct SidebarResize {
    focus: FocusHandle,
    press: std::cell::Cell<Option<(Pixels, Pixels)>>,
}

impl Render for ResizeServerList {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Workspace {
    pub(crate) fn server_panel_focus(win: &mut Window, cx: &mut Context<Self>) -> FocusHandle {
        let focus = cx.focus_handle();
        cx.on_focus_out(&focus, win, |w, _, win, cx| {
            if w.floating_sidebar() {
                w.collapse_floating();
                if win.has_active_dialog(cx) {
                    // Closing a dialog would otherwise restore its now hidden trigger.
                    w.server_dialog_return = Some(cx.on_focus_lost(win, |w, win, cx| {
                        if !win.has_active_dialog(cx) {
                            w.server_dialog_return = None;
                            if win.focused(cx).is_none_or(|f| !f.is_rendered(win)) {
                                win.focus(&w.focus, cx);
                                cx.notify();
                            }
                        }
                    }));
                } else if !win.is_window_active() || win.focused(cx).is_none() {
                    win.focus(&w.focus, cx);
                }
                cx.notify();
            }
        })
        .detach();
        focus
    }

    pub(crate) fn servers_visible(&self) -> bool {
        self.server_view.visible && self.servers.is_some()
    }

    pub(crate) fn floating_servers(&self) -> bool {
        self.servers_visible() && !self.server_view.pinned
    }

    pub(crate) fn floating_sidebar(&self) -> bool {
        self.floating_servers()
            || (self.server_view.commands_visible && !self.server_view.commands_pinned)
            || self.visible_plugins().any(|(_, section)| !section.pinned)
    }

    fn sidebar_pinned(&self) -> bool {
        (self.servers_visible() && self.server_view.pinned)
            || (self.server_view.commands_visible && self.server_view.commands_pinned)
            || self.visible_plugins().any(|(_, section)| section.pinned)
    }

    fn collapse_floating(&mut self) {
        self.server_view.visible &= self.server_view.pinned;
        self.server_view.commands_visible &= self.server_view.commands_pinned;
        for section in &mut self.plugin_sections {
            section.visible &= section.pinned;
        }
    }

    pub(crate) fn dismiss_sidebar(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.floating_sidebar() {
            return false;
        }
        self.collapse_floating();
        win.focus(&self.focus, cx);
        cx.notify();
        true
    }

    pub(crate) fn restore_servers(
        &mut self,
        mut state: ServerView,
        legacy: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if legacy && state == ServerView::default() {
            state.pinned = true;
            state.visible = true;
        }
        state.width = state.width.max(MIN_WIDTH);
        self.server_view = state;
        if state.commands_visible {
            self.ensure_library(win, cx);
        }
        if state.visible && self.servers.is_none() && crate::menus::Item::Servers.available() {
            self.servers = Some(Manager::sidebar(self, None, win, cx));
        }
        if self.floating_servers() {
            win.focus(&self.server_focus, cx);
        }
    }

    // Moving focus outside the panel dismisses every unpinned tool on the next frame.
    pub(crate) fn focus_after_tool_closed(&self, win: &mut Window, cx: &mut Context<Self>) {
        if self.servers_visible()
            || self.server_view.commands_visible
            || self.visible_plugins().next().is_some()
        {
            win.focus(&self.server_focus, cx);
        } else {
            win.focus(&self.focus, cx);
        }
    }

    pub(crate) fn toggle_servers(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !crate::menus::Item::Servers.available() {
            return;
        }
        self.server_view.visible = !self.servers_visible();
        if self.server_view.visible {
            self.server_dialog_return = None;
            self.expanded = false;
            if self.servers.is_none() {
                self.servers = Some(Manager::sidebar(self, None, win, cx));
            }
            if let Some(manager) = &self.servers {
                manager.update(cx, |m, cx| m.focus_search(win, cx));
            }
        } else {
            self.focus_after_tool_closed(win, cx);
        }
        cx.notify();
    }

    pub(crate) fn dismiss_servers(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.floating_servers() {
            return false;
        }
        self.toggle_servers(win, cx);
        true
    }

    fn max_server_width(&self, window: &Window) -> Pixels {
        let rem = window.rem_size();
        let rail = if self.settings.bars.rail {
            rem * 2.
        } else {
            px(0.)
        };
        let available = (window.viewport_size().width - rail).max(px(0.));
        if self.sidebar_pinned() {
            // Leave a strip of the file pane accessible in compact windows.
            let reserved = (rem * 12.).min(available * 0.25);
            (available - reserved)
                .max(rem * f32::from(MIN_WIDTH))
                .min(available)
        } else {
            available
        }
    }

    pub(crate) fn narrow_sidebar(&self, window: &Window) -> bool {
        self.panel_width(window) < window.rem_size() * f32::from(DEFAULT_WIDTH)
    }

    fn panel_width(&self, window: &Window) -> Pixels {
        let width =
            f32::from(self.server_view.width) + f32::from(self.server_view.width_fraction) / 256.;
        (window.rem_size() * width).min(self.max_server_width(window))
    }

    fn resize_servers(&mut self, requested: Pixels, win: &Window, cx: &mut Context<Self>) {
        let width =
            (requested.min(self.max_server_width(win)) / win.rem_size()).max(f32::from(MIN_WIDTH));
        let parts = ((width * 256.).round() as u16).to_be_bytes();
        if [self.server_view.width, self.server_view.width_fraction] != parts {
            [self.server_view.width, self.server_view.width_fraction] = parts;
            cx.notify();
        }
    }

    fn server_resize_handle(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let state = window.use_keyed_state("server-resize-state", cx, |_, cx| SidebarResize {
            focus: cx.focus_handle(),
            press: Default::default(),
        });
        let focus = state.read(cx).focus.clone();
        let (edge, direction) = if self.server_view.right {
            (HandleEdge::Leading, -1.)
        } else {
            (HandleEdge::Trailing, 1.)
        };
        // Keep the grab point fixed even if the handle moves between frames.
        let width = self.panel_width(window);
        let press = state.clone();
        let owner = cx.weak_entity();
        let resize = move |x: Pixels, win: &Window, cx: &mut App| {
            if let Some((start_x, start_width)) = state.read(cx).press.get() {
                let requested = start_width + (x - start_x) * direction;
                let _ = owner.update(cx, |w, cx| {
                    // A plain click must not save a width constrained by the window.
                    if requested != w.panel_width(win) {
                        w.resize_servers(requested, win, cx);
                    }
                });
            }
        };
        // A fast drag can start on the only move GPUI receives. The release
        // may also be farther than the last move, outside the handle.
        let finish = {
            let resize = resize.clone();
            let state = press.clone();
            move |event: &MouseUpEvent, win: &mut Window, cx: &mut App| {
                if event.button == MouseButton::Left {
                    resize(event.position.x, win, cx);
                    state.read(cx).press.set(None);
                }
            }
        };
        let maximum = f64::from(self.max_server_width(window) / window.rem_size());
        let hint = if self.server_view.commands_visible {
            "snippet.resize"
        } else {
            "ssh.sidebar.resize"
        };
        resize_handle("server-resize", Axis::Horizontal)
            .inside(edge)
            .track_focus(&focus)
            .tab_stop(true)
            .role(Role::Splitter)
            .aria_label(label(if self.server_view.commands_visible {
                "snippet.library"
            } else {
                "ssh.sidebar.servers"
            }))
            .aria_description(label(hint))
            .aria_orientation(Orientation::Vertical)
            .aria_numeric_value(f64::from(width / window.rem_size()))
            .aria_numeric_value_step(1.)
            .aria_min_numeric_value(maximum.min(f64::from(MIN_WIDTH)))
            .aria_max_numeric_value(maximum)
            .tooltip(move |win, cx| Tooltip::new(label(hint)).build(win, cx))
            .focus_visible(|s| s.bg(cx.theme().primary))
            .on_key_down(cx.listener(move |w, event: &KeyDownEvent, win, cx| {
                let delta = match event.keystroke.key.as_str() {
                    "left" => -win.rem_size(),
                    "right" => win.rem_size(),
                    _ => return,
                };
                w.resize_servers(w.panel_width(win) + delta * direction, win, cx);
                win.prevent_default();
                cx.stop_propagation();
            }))
            .on_click(cx.listener(move |w, event: &ClickEvent, win, cx| {
                // A drag leaves keyboard focus in the current pane. A click
                // explicitly targets the divider for keyboard adjustment.
                win.focus(&focus, cx);
                if event.click_count() == 2 {
                    w.server_view.width = DEFAULT_WIDTH;
                    w.server_view.width_fraction = 0;
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                press.read(cx).press.set(Some((event.position.x, width)));
            })
            .capture_any_mouse_up(finish.clone())
            .on_mouse_up_out(MouseButton::Left, finish)
            .on_drag(ResizeServerList, {
                let resize = resize.clone();
                move |_, _, win, cx| {
                    resize(win.mouse_position().x, win, cx);
                    cx.new(|_| ResizeServerList)
                }
            })
            .on_drag_move(move |event: &DragMoveEvent<ResizeServerList>, win, cx| {
                resize(event.event.position.x, win, cx);
            })
    }

    pub(crate) fn with_servers(
        &self,
        body: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = self.servers_visible() && !self.expanded;
        let library = self.server_view.commands_visible && !self.expanded;
        let plugins = !self.expanded && self.visible_plugins().next().is_some();
        let pinned = !self.expanded && self.sidebar_pinned();
        let side = self.server_view.right;
        let title = label("ssh.sidebar.servers");
        let panel = |window: &mut Window, cx: &mut Context<Self>| {
            div()
                .id("workspace-sidebar")
                .relative()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .h_full()
                .w(self.panel_width(window))
                .bg(cx.theme().sidebar)
                .occlude()
                .track_focus(&self.server_focus)
                .on_key_down(cx.listener(|w, event: &KeyDownEvent, win, cx| {
                    if event.keystroke.key == "escape"
                        && !win.has_active_dialog(cx)
                        && w.dismiss_sidebar(win, cx)
                    {
                        cx.stop_propagation();
                    }
                }))
                .when(shown, |d| {
                    d.child(
                        div()
                            .id("server-list")
                            .border_color(cx.theme().border)
                            .when(side, |d| d.border_l_1())
                            .when(!side, |d| d.border_r_1())
                            .test_support()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .overflow_hidden()
                            .children(self.servers.clone()),
                    )
                })
                .when(library, |d| {
                    d.child(
                        div()
                            .id("library-panel")
                            .border_color(cx.theme().border)
                            .when(side, |d| d.border_l_1())
                            .when(!side, |d| d.border_r_1())
                            .test_support()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .overflow_hidden()
                            .when(shown, |d| d.border_t_1().border_color(cx.theme().border))
                            .children(self.command_library.clone())
                            .with_animation("library-enter", commands::opening(), |d, t| {
                                d.opacity(t)
                            }),
                    )
                })
                .children(
                    self.visible_plugins()
                        .map(|(index, section)| self.render_plugin_section(index, section, cx)),
                )
                .child(self.server_resize_handle(window, cx))
        };
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .when(!self.expanded && self.settings.bars.rail, |d| {
                d.child(
                    div()
                        .flex()
                        .id("workspace-rail")
                        .test_support()
                        .overflow_y_scroll()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .py_1()
                        .w(rems(2.))
                        .flex_shrink_0()
                        .h_full()
                        .bg(cx.theme().sidebar.opacity(0.72))
                        .border_r_1()
                        .border_color(cx.theme().border)
                        .when(crate::menus::Item::Servers.available(), |d| {
                            d.child(
                                rail_button(
                                    "server-button",
                                    title.clone(),
                                    Icon::new(assets::IconName::MonitorDot),
                                    shown,
                                    window,
                                    cx,
                                )
                                .tooltip(format!("{title}  {}", itinavis::shortcut("Ctrl+N")))
                                .on_click(cx.listener(|w, _, win, cx| w.toggle_servers(win, cx))),
                            )
                        })
                        .child(
                            rail_button(
                                "commands-library",
                                label("snippet.library"),
                                Icon::new(assets::IconName::SquarePlay).text_color(cx.theme().link),
                                library,
                                window,
                                cx,
                            )
                            .on_click(cx.listener(|w, _, win, cx| w.toggle_library(win, cx))),
                        )
                        .children(self.plugin_sections.iter().enumerate().map(
                            |(index, section)| self.plugin_rail_button(index, section, window, cx),
                        )),
                )
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .min_w_0()
                    .min_h_0()
                    .flex_1()
                    .h_full()
                    .when(pinned && !side, |d| d.child(panel(window, cx)))
                    .child(div().min_h_0().min_w_0().flex_1().h_full().child(body))
                    .when(pinned && side, |d| d.child(panel(window, cx)))
                    .when((shown || library || plugins) && !pinned, |d| {
                        d.child(
                            panel(window, cx)
                                .absolute()
                                .top_0()
                                .shadow_lg()
                                .when(side, |d| d.right_0())
                                .when(!side, |d| d.left_0())
                                .with_animation("servers-enter", commands::opening(), |d, t| {
                                    d.opacity(t)
                                }),
                        )
                    }),
            )
            .into_any_element()
    }

    pub(super) fn move_servers(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let open = Self::workspace_window(self.local.clone(), cx);
        let mut state = self.server_view;
        state.commands_visible = false;
        state.pinned = true;
        state.visible = true;
        cx.spawn_in(win, async move |w, cx| {
            let Ok((handle, destination)) = open.await else {
                return;
            };
            let shown = handle.update(cx, |_, other, cx| {
                destination.update(cx, |w, cx| {
                    w.restore_servers(state, false, other, cx);
                    cx.notify();
                });
            });
            if shown.is_ok() {
                let _ = w.update_in(cx, |w, win, cx| {
                    if w.servers_visible() {
                        w.toggle_servers(win, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn quick_connect(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !SshChannels::current().terminal {
            self.notice = Some(label("plugins.unavailable"));
            cx.notify();
            return;
        }
        let host = cx.new(|cx| InputState::new(win, cx).placeholder(label("ssh.host")));
        let user = cx.new(|cx| InputState::new(win, cx).placeholder(profiles::system_user()));
        let port = cx.new(|cx| InputState::new(win, cx).default_value("22"));
        let key =
            cx.new(|cx| InputState::new(win, cx).placeholder(label("ssh.authentication.auto")));
        let owner = cx.weak_entity();
        let anchor = self.active;
        host.update(cx, |f, cx| f.focus(win, cx));
        win.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let mut dialog = dialog
                .confirm()
                .title(label("ssh.sidebar.quick_connect"))
                .footer(buttons("ssh.login"));
            for (name, field) in [
                ("ssh.host", &host),
                ("ssh.port", &port),
                ("ssh.user", &user),
            ] {
                dialog = dialog
                    .child(label(name))
                    .child(Input::new(field).id(name).aria_label(label(name)));
            }
            let (host, user, port, key) = (host.clone(), user.clone(), port.clone(), key.clone());
            let picker = key.clone();
            dialog
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("pick-quick-key")
                                .small()
                                .label(label("ssh.credentials.pick_key"))
                                .on_click(move |_, win, cx| {
                                    key_picker::pick_for_input(&picker, win, cx);
                                }),
                        )
                        .child(
                            div().min_w_0().flex_1().child(
                                Input::new(&key)
                                    .id("quick-key")
                                    .small()
                                    .cleanable(true)
                                    .aria_label(label("ssh.keyfile")),
                            ),
                        ),
                )
                .child(div().text_xs().child(label("ssh.hints.auto")))
                .on_ok(move |_, win, cx| {
                    let host = host.read(cx).value().trim().to_owned();
                    let user = user.read(cx).value().trim().to_owned();
                    let user = if user.is_empty() {
                        profiles::system_user()
                    } else {
                        user
                    };
                    let profile = catalog::Profile {
                        storage: None,
                        id: 0,
                        name: String::new(),
                        group: String::new(),
                        favorite: false,
                        host,
                        port: port.read(cx).value().parse().unwrap_or_default(),
                        user,
                        private_key: key.read(cx).value().trim().to_owned(),
                        agent: None,
                        prefs: Preferences::default(),
                    };
                    if let Err(key) = profile.validate() {
                        let _ = owner.update(cx, |w, cx| {
                            w.notice = Some(label(key));
                            cx.notify();
                        });
                        return false;
                    }
                    let req = Request::from_profile(&profile, &catalog::Catalog::default(), anchor);
                    let owner = owner.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = owner.update(cx, |w, cx| w.queue_connections(vec![req], win, cx));
                    });
                    true
                })
        });
    }

    pub(crate) fn open_saved_profile(&mut self, id: u64, win: &mut Window, cx: &mut Context<Self>) {
        self.resolve_profile(ProfileRef::Id(id), None, win, cx);
    }

    pub(crate) fn can_reconnect_tab(&self, tab: tabs::TabId, cx: &App) -> bool {
        let Some(slot) = self.files.get(&tab) else {
            return false;
        };
        if slot.resume_state.get().is_some()
            || self.locked(tab, cx)
            || slot.pane.read(cx).path_locked()
        {
            return false;
        }
        if let Some(attempt) = &slot.attempt {
            return attempt.read(cx).can_retry();
        }
        if let Some(resume) = &slot.resume {
            return matches!(
                resume,
                tabs::Resume::Server {
                    profile: Some(_),
                    ..
                }
            ) && resume.blocker().is_none();
        }
        slot.connection_lost(cx)
    }

    pub(crate) fn can_batch_reconnect_tab(&self, tab: tabs::TabId, cx: &App) -> bool {
        if !self.can_reconnect_tab(tab, cx) {
            return false;
        }
        let slot = &self.files[&tab];
        // Manual and nested routes need an explicit first hop in their own dialog.
        slot.attempt.is_some()
            || slot.session.as_ref().is_none_or(|live| {
                live.has_ssh_transport()
                    && (live.profile.is_some() || live.diagnostics.quick_profile.is_some())
            })
    }

    pub(crate) fn reconnect_tabs(
        &mut self,
        ids: &[tabs::TabId],
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut saved = Vec::new();
        for &tab in ids {
            if !self.can_batch_reconnect_tab(tab, cx) {
                continue;
            }
            let slot = &self.files[&tab];
            let profile = match &slot.resume {
                Some(tabs::Resume::Server { profile, .. }) => *profile,
                _ => slot.session.as_ref().and_then(|live| live.profile),
            };
            if slot.attempt.is_none()
                && let Some(profile) = profile
            {
                slot.set_resume_state(Some(tabs::TabState::Connecting), cx);
                saved.push((tab, ProfileRef::Id(profile), Some(slot.pane.entity_id())));
            } else {
                self.reconnect_tab(tab, win, cx);
            }
        }
        if !saved.is_empty() {
            self.resolve_profiles(saved, win, cx);
        }
    }

    pub(crate) fn reconnect_tab(
        &mut self,
        tab: tabs::TabId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.files.get(&tab) else {
            return;
        };
        if slot.resume_state.get().is_some()
            || self.locked(tab, cx)
            || slot.pane.read(cx).path_locked()
        {
            return;
        }
        if let Some(attempt) = &slot.attempt {
            // Retry notifies the owning workspace. Release its current borrow first.
            let attempt = attempt.downgrade();
            win.defer(cx, move |win, cx| {
                let _ = attempt.update(cx, |a, cx| a.retry_failed(win, cx));
            });
            return;
        }
        if slot.resume.is_some() {
            self.connect_restored_tab(tab, win, cx);
            return;
        }
        if !slot.connection_lost(cx) {
            return;
        }
        self.select_tab(tab, win, cx);
        let slot = &self.files[&tab];
        if let Some(session) = &slot.session {
            if let Some(profile) = session.profile {
                let pane = slot.pane.entity_id();
                slot.set_resume_state(Some(tabs::TabState::Connecting), cx);
                self.resolve_profile(ProfileRef::Id(profile), Some(pane), win, cx);
            } else if let Some(profile) = &session.diagnostics.quick_profile {
                let mut req = Request::from_profile(profile, &catalog::Catalog::default(), tab);
                if self.resume_target(&mut req, Some(slot.pane.entity_id()), cx) {
                    self.queue_connections(vec![req], win, cx);
                }
            } else {
                // A manual or nested route needs the user to select its first hop.
                self.connect_at(Some(tab), win, cx);
            }
        } else {
            slot.set_resume_state(Some(tabs::TabState::Connecting), cx);
            self.clone_local_terminal(tab, None, win, cx);
        }
    }

    pub(crate) fn connect_restored_tab(
        &mut self,
        tab: tabs::TabId,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.files.get(&tab) else {
            return;
        };
        let Some(
            restore @ tabs::Resume::Server {
                profile: Some(profile),
                ..
            },
        ) = &slot.resume
        else {
            return;
        };
        if restore.blocker().is_some() || slot.resume_state.get().is_some() {
            return;
        }
        let (profile, pane) = (*profile, slot.pane.entity_id());
        slot.set_resume_state(Some(tabs::TabState::Connecting), cx);
        self.activate(tab, cx);
        self.resolve_profile(ProfileRef::Id(profile), Some(pane), win, cx);
    }

    pub(crate) fn open_server_address(
        &mut self,
        address: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.resolve_profile(ProfileRef::Address(address.to_owned()), None, win, cx);
    }

    fn resolve_profile(
        &mut self,
        reference: ProfileRef,
        exact: Option<EntityId>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.resolve_profiles(vec![(self.active, reference, exact)], win, cx);
    }

    fn resolve_profiles(
        &mut self,
        targets: Vec<(tabs::TabId, ProfileRef, Option<EntityId>)>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = settings::config_file("ssh-profiles.json");
        let job = cx.background_spawn(async move {
            let data = path.ok().and_then(|path| catalog::load(&path).ok());
            targets
                .into_iter()
                .map(|(anchor, reference, exact)| {
                    let saved = matches!(reference, ProfileRef::Id(_));
                    let result = data
                        .as_ref()
                        .ok_or("ssh.profile.read_error")
                        .and_then(|data| reference.request(data, anchor));
                    (anchor, exact, saved, result)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn_in(win, async move |w, cx| {
            let results = job.await;
            let _ = w.update_in(cx, |w, win, cx| {
                let mut requests = Vec::new();
                let mut failure = None;
                for (anchor, exact, saved, result) in results {
                    if let Some(pane) = exact {
                        let Some(slot) =
                            w.files.get(&anchor).filter(|s| s.pane.entity_id() == pane)
                        else {
                            continue;
                        };
                        slot.set_resume_state(None, cx);
                    }
                    match result {
                        Ok(mut req) => {
                            if saved && !w.resume_target(&mut req, exact, cx) && exact.is_some() {
                                continue;
                            }
                            requests.push(req);
                        }
                        Err(key) => failure = Some(key),
                    }
                }
                if !requests.is_empty() {
                    w.queue_saved_requests(requests, win, cx);
                }
                if let Some(key) = failure {
                    w.notice = Some(label(key));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn resume_target(
        &self,
        req: &mut Request,
        exact: Option<EntityId>,
        cx: &App,
    ) -> bool {
        let ssh = req.storage.is_none();
        if let Some(entity) = exact
            && let Some(slot) = self.files.get(&req.anchor)
            && let Some(live) = &slot.session
        {
            if entity != slot.pane.entity_id()
                || live.profile != req.profile
                || !slot.connection_lost(cx)
                || !live.has_ssh_transport()
                || !ssh
            {
                return false;
            }
            // Recreate just this tab, even for a profile that normally opens a pair.
            req.target = Destination::Active;
            req.replace = Some(entity);
            req.restored = true;
            req.prefs.local_dir = None;
            req.prefs.mode = Some(if slot.terminal_tab {
                Mode::Terminal
            } else {
                Mode::Files
            });
            if !slot.terminal_tab
                && !slot.is_elevated(cx)
                && let Some(path) = saved_sftp_path(&slot.pane.read(cx).folder().host_folder().path)
            {
                req.prefs.remote_dir = Some(path.to_string_lossy().to_string());
            }
            return true;
        }
        // A user clicking Connect on a specific tab requests its saved mode,
        // even if startup or double-click preferences have changed since then.
        let mode = match self.settings.startup.mode {
            _ if exact.is_some() => None,
            view::WorkMode::Ssh if ssh => Some(Mode::Terminal),
            view::WorkMode::Both if ssh => Some(Mode::Both),
            _ => None,
        };
        req.prefs.mode = mode.or(req.prefs.mode);
        let found = self
            .files
            .iter()
            .filter_map(|(&id, slot)| {
                let restore = slot.resume.as_ref()?;
                let tabs::Resume::Server {
                    profile,
                    files,
                    terminal,
                    folder,
                    ..
                } = restore
                else {
                    return None;
                };
                if profile.is_none()
                    || restore.blocker().is_some()
                    || *profile != req.profile
                    || slot.session.is_some()
                    || slot.attempt.is_some()
                    || exact.is_some_and(|pane| id != req.anchor || slot.pane.entity_id() != pane)
                {
                    return None;
                }
                let saved = match (*files, *terminal) {
                    (true, true) => Mode::Both,
                    (_, true) => Mode::Terminal,
                    _ => Mode::Files,
                };
                let score = (Some(saved) == mode, id == self.active);
                Some((score, id, slot.pane.entity_id(), saved, folder))
            })
            .max_by_key(|row| row.0);
        if let Some((_, id, entity, previous, folder)) = found {
            req.anchor = id;
            req.target = Destination::Active;
            req.replace = Some(entity);
            req.restored = true;
            if ssh {
                req.prefs.mode = Some(mode.unwrap_or(previous));
                if let Some(path) = folder.as_deref().and_then(saved_sftp_path) {
                    req.prefs.remote_dir = Some(path.to_string_lossy().to_string());
                }
            }
            true
        } else {
            false
        }
    }
}

enum ProfileRef {
    Id(u64),
    Address(String),
}

#[::core::prelude::v1::test]
fn address_requires_an_unambiguous_profile_and_safe_server_path() {
    let profile = catalog::Profile {
        storage: None,
        id: 7,
        name: "Example server".into(),
        group: String::new(),
        favorite: false,
        host: "example.invalid".into(),
        port: 22,
        user: "test".into(),
        private_key: String::new(),
        agent: None,
        prefs: Preferences::default(),
    };
    let mut data = catalog::Catalog::default();
    data.save_profile(profile.clone()).unwrap();
    let request =
        |s: &str, data: &catalog::Catalog| ProfileRef::Address(s.to_owned()).request(data, 1);
    let req = request("sftp://Example%20server/dir/file", &data).unwrap();
    assert_eq!(req.profile, Some(7));
    assert_eq!(req.prefs.mode, Some(Mode::Files));
    assert_eq!(req.prefs.remote_dir.as_deref(), Some("/dir/file"));
    let req = request("ssh://Example%20server", &data).unwrap();
    assert_eq!(req.prefs.mode, Some(Mode::Terminal));
    for bad in [
        "sftp://Example server/%2e%2e",
        "sftp://another",
        "ssh://Example server//",
        "http://Example server/",
    ] {
        assert!(request(bad, &data).is_err());
    }
    let mut other = profile;
    other.id = 9;
    other.group = "team".into();
    data.save_profile(other).unwrap();
    assert!(request("ssh://Example server/", &data).is_err());
}

impl ProfileRef {
    fn request(self, data: &catalog::Catalog, anchor: PaneId) -> Result<Request, &'static str> {
        let missing = "ssh.error.missing_profile";
        match self {
            Self::Id(id) => {
                let profile = data.profile(id).ok_or(missing)?;
                Ok(Request::from_profile(profile, data, anchor))
            }
            Self::Address(address) => {
                let (scheme, rest) = address.split_once("://").ok_or(missing)?;
                let (name, path) = rest
                    .split_once('/')
                    .map_or((rest, None), |(n, p)| (n, Some(p)));
                let name = percent_encoding::percent_decode_str(name)
                    .decode_utf8()
                    .map_err(|_| missing)?;
                let mut candidates = data
                    .profiles
                    .iter()
                    .filter(|p| p.name.to_lowercase() == name.to_lowercase());
                let profile = candidates.next().ok_or(missing)?;
                if candidates.next().is_some() || profile.storage.is_some() {
                    return Err(missing);
                }
                let mut req = Request::from_profile(profile, data, anchor);
                req.prefs.mode = Some(match scheme.to_ascii_lowercase().as_str() {
                    "sftp" => Mode::Files,
                    "ssh" => Mode::Terminal,
                    _ => return Err(missing),
                });
                if let Some(path) = path {
                    let path = percent_encoding::percent_decode_str(path)
                        .decode_utf8()
                        .map_err(|_| "server.layout.remote_error")?;
                    req.prefs.remote_dir = Some(format!("/{path}"));
                }
                req.prefs.validate()?;
                Ok(req)
            }
        }
    }
}

impl Request {
    pub(super) fn from_profile(
        p: &catalog::Profile,
        data: &catalog::Catalog,
        anchor: PaneId,
    ) -> Self {
        Self {
            via: None,
            method: p.method(false),
            original: p.clone(),
            keys: data.keys_for(p),
            storage: p.storage.clone(),
            credentials: None,
            options: p.options(String::new()),
            profile: (p.id != 0).then_some(p.id),
            prefs: p.connection_prefs(&data.defaults),
            anchor,
            replace: None,
            restored: false,
            follow_previous: false,
            target: Destination::Tab,
        }
    }
}
