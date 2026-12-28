//! One content menu is shared by the tab strip, terminal and keyboard.
//! Only the explicit split commands request a different pane.
use super::*;
use gpui_kit::base::Popup;
use itinavis_plugins::{Plugin, enabled};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Content {
    Files,
    Drives,
    LocalShell,
    Stream,
    Sftp,
    Ssh,
    EnterHost,
    Connect,
    Servers,
}

pub(crate) struct TabPopup {
    id: TabId,
    menu: Entity<PopupMenu>,
    _dismiss: Subscription,
}

impl Workspace {
    pub(crate) fn new_tab_button(&self, id: TabId, cx: &Context<Self>) -> impl IntoElement + use<> {
        let anchor = if self.settings.tab_bar.bottom {
            Anchor::BottomLeft
        } else {
            Anchor::TopLeft
        };
        let showing = self.tab_popup.as_ref().is_some_and(|p| p.id == id);
        let key = if self.settings.legacy_pane_keys {
            "Ctrl+Shift+T"
        } else {
            "Ctrl+T"
        };
        let button = Button::new(("tab-add", self.group(id)))
            .small()
            .ghost()
            .open(showing)
            .aria_expanded(showing)
            .icon(
                gpui_kit::component::Icon::new(assets::IconName::Plus)
                    .relative()
                    .top(if self.settings.tab_bar.bottom {
                        rems(-0.125)
                    } else {
                        rems(0.125)
                    }),
            )
            .accessibility_label(label("tabs.new"))
            .tooltip(format!(
                "{}  {}",
                label("tabs.new"),
                itinavis::shortcut(key)
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, _, win, cx| {
                    // An outside press already dismisses an open PopupMenu.
                    win.prevent_default();
                    cx.stop_propagation();
                    if !showing {
                        w.choose_tab(id, None, win, cx);
                    }
                }),
            )
            .on_click(cx.listener(move |w, event, win, cx| {
                if matches!(event, ClickEvent::Keyboard(_)) && !showing {
                    w.choose_tab(id, None, win, cx);
                }
            }));
        self.tab_menu_popup(id, button, anchor)
    }

    pub(crate) fn tab_menu_popup(
        &self,
        id: TabId,
        trigger: impl IntoElement,
        anchor: Anchor,
    ) -> Popup {
        let popup = Popup::new(("strip-options", id), trigger)
            .anchor(anchor)
            .offset(px(4.))
            .flex_shrink_0();
        if let Some(open) = self.tab_popup.as_ref().filter(|p| p.id == id) {
            let shift = if anchor == Anchor::BottomLeft {
                4.
            } else {
                -4.
            };
            popup.content(
                div().relative().child(open.menu.clone()).with_animation(
                    "tab-menu-enter",
                    Animation::new(std::time::Duration::from_millis(120))
                        .with_easing(|t| 1. - (1. - t).powi(3)),
                    move |d, t| d.top(px(shift * (1. - t))),
                ),
            )
        } else {
            popup
        }
    }

    pub(crate) fn choose_tab(
        &mut self,
        id: TabId,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.tab_choices(id, split, win.focused(cx), win, cx) else {
            return;
        };
        let dismiss = cx.subscribe(&menu, |w, menu, _: &DismissEvent, cx| {
            if w.tab_popup.as_ref().is_some_and(|p| p.menu == menu) {
                w.tab_popup = None;
                cx.notify();
            }
        });
        menu.focus_handle(cx).focus(win, cx);
        self.tab_popup = Some(TabPopup {
            id,
            menu,
            _dismiss: dismiss,
        });
        cx.notify();
    }

    /// Build choices for the tab that owned the panel before the menu took focus.
    /// The caller can display them on a plus button or as a native submenu.
    pub(crate) fn tab_choices(
        &self,
        id: TabId,
        split: Option<SplitAxis>,
        previous: Option<FocusHandle>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<PopupMenu>> {
        let slot = self.files.get(&id)?;
        if !menus::Item::New.available() {
            return None;
        }
        let source = slot.pane.entity_id();
        let choices = self.tab_contents(id, cx);
        let owner = cx.weak_entity();
        Some(PopupMenu::build(win, cx, |menu, win, cx| {
            let mut item = |what, key: &'static str, icon: assets::IconName| {
                let owner = owner.clone();
                let shell = if what == Content::LocalShell {
                    Shell::preview_local_shell(cx)
                } else {
                    None
                };
                PopupMenuItem::element(move |_, _| {
                    let title = shell
                        .as_ref()
                        .and_then(|preview| preview.get())
                        .cloned()
                        .unwrap_or_else(|| label(key));
                    div()
                        .id((key, id))
                        .test_support()
                        .aria_label(title.clone())
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(title)
                })
                .accessibility_label(label(key))
                .icon(icon)
                .on_click(move |_, win, cx| {
                    // Restore focus before opening a shell, a file tab or the server manager.
                    let owner = owner.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = owner.update(cx, |w, cx| {
                            if w.files
                                .get(&id)
                                .is_some_and(|s| s.pane.entity_id() == source)
                            {
                                w.create_view(id, what, split, win, cx);
                            }
                        });
                    });
                })
            };
            let title = match split {
                None => "tabs.new",
                Some(SplitAxis::Columns) => "pane.columns",
                Some(SplitAxis::Rows) => "pane.rows",
            };
            let menu = menu
                .accessibility_label(label(title))
                .action_context(previous.unwrap_or_else(|| self.focus.clone()))
                .min_w((win.rem_size() * 14.).min(win.viewport_size().width - px(16.)))
                .scrollable(true)
                .max_h((win.viewport_size().height - px(24.)).max(px(64.)));
            choices.into_iter().fold(menu, |menu, choice| match choice {
                Some((what, key, icon)) => menu.item(item(what, key, icon)),
                None => menu.separator(),
            })
        }))
    }

    pub(crate) fn tab_contents(
        &self,
        id: TabId,
        cx: &App,
    ) -> Vec<Option<(Content, &'static str, assets::IconName)>> {
        use assets::IconName as Icon;
        let files = enabled(Plugin::Files);
        let local = enabled(Plugin::LocalTerminal);
        let servers = menus::Item::Servers.available();
        // Keep the standard popup compact. Without a file browser,
        // direct serial/TCP sessions must remain reachable from the plus.
        let stream = !files && menus::Item::Stream.available();
        let channels = !self.locked(id, cx)
            && self
                .files
                .get(&id)
                .and_then(|slot| slot.session.as_ref())
                .is_some_and(|s| s.has_ssh_transport() && !s.disconnected());
        let mut choices = Vec::new();
        if files {
            choices.push(Some((Content::Files, "tabs.new_tab.files", Icon::Folder)));
            choices.push(Some((Content::Drives, "drives.all", Icon::Monitor)));
        }
        if local {
            choices.push(Some((
                Content::LocalShell,
                "tabs.new_tab.shell",
                Icon::SquareTerminal,
            )));
        }
        if (files || local) && (servers || stream) {
            choices.push(None);
        }
        if stream {
            choices.push(Some((Content::Stream, "stream.session", Icon::Terminal)));
        }
        if channels && enabled(Plugin::Sftp) {
            choices.push(Some((Content::Sftp, "tabs.new_tab.sftp", Icon::FolderOpen)));
        }
        if channels && remote::ssh_terminal_available(enabled) {
            choices.push(Some((Content::Ssh, "tabs.new_tab.ssh", Icon::Terminal)));
        }
        if menus::Item::EnterHost.available() {
            choices.push(Some((
                Content::EnterHost,
                "ssh.sidebar.quick_connect",
                Icon::Zap,
            )));
        }
        if menus::Item::Connect.available() {
            choices.push(Some((Content::Connect, "ssh.quick.connect", Icon::Link)));
        }
        if servers {
            choices.push(Some((
                Content::Servers,
                "ssh.sidebar.servers",
                Icon::Network,
            )));
        }
        choices
    }

    pub(crate) fn create_view(
        &mut self,
        id: TabId,
        what: Content,
        split: Option<SplitAxis>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match what {
            Content::LocalShell => self.new_local_shell(id, split, win, cx),
            Content::Stream => self.stream_dialog_at(id, split, win, cx),
            Content::EnterHost => self.enter_host_at(id, split, win, cx),
            Content::Connect => self.connection_form_at(id, split, "", win, cx),
            Content::Servers => self.choose_server_at(id, split, win, cx),
            Content::Sftp | Content::Ssh => {
                self.open_channel(id, matches!(what, Content::Ssh), split, win, cx)
            }
            Content::Files | Content::Drives => {
                let folder = std::iter::once(id)
                    .chain(
                        self.recent
                            .iter()
                            .rev()
                            .copied()
                            .filter(|tab| self.files.contains_key(tab)),
                    )
                    .chain(self.files.keys().copied().rev())
                    .find_map(|tab| {
                        let slot = &self.files[&tab];
                        let pane = slot.pane.read(cx);
                        (slot.session.is_none()
                            && slot.attempt.is_none()
                            && slot.resume.is_none()
                            && !slot.terminal_tab
                            && !pane.folder().source.is_remote())
                        .then(|| pane.folder().clone())
                    })
                    .unwrap_or_else(|| self.local.clone());
                if let Some(axis) = split {
                    self.dismiss_preview();
                    self.solo = false;
                    self.expanded = false;
                    let new_id = self.split_leaf(id, axis);
                    self.add_files(new_id, folder, win, cx);
                    self.select_tab(new_id, win, cx);
                } else {
                    self.create_tab(id, Some(folder), win, cx);
                }
                if matches!(what, Content::Drives) {
                    self.update_pane(cx, FilePane::show_computer);
                }
            }
        }
    }

    // Keep rapid duplication from the keyboard for ordinary local folders.
    pub(crate) fn keyboard_tab(
        &mut self,
        command: menus::Item,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = &self.files[&self.active];
        let p = slot.pane.read(cx);
        if enabled(Plugin::Files)
            && slot.session.is_none()
            && slot.attempt.is_none()
            && slot.resume.is_none()
            && !slot.terminal_tab
            && !p.is_computer()
            && !p.folder().source.is_remote()
        {
            if command == menus::Item::New {
                self.create_tab(self.active, None, win, cx);
            } else {
                self.split(SplitAxis::Columns, win, cx);
            }
        } else {
            self.perform(command, win, cx);
        }
    }
}
