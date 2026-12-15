//! One content menu is shared by the tab strip, terminal and keyboard.
//! Only the explicit split commands request a different pane.
use super::*;
use gpui_kit::base::Popup;
use itinavis_plugins::{Plugin, enabled};

#[derive(Clone, Copy)]
enum Content {
    Files,
    Drives,
    LocalShell,
    Stream,
    Sftp,
    Ssh,
    Servers,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabTrigger {
    Strip,
    Terminal,
}

pub(crate) struct TabPopup {
    id: TabId,
    trigger: TabTrigger,
    menu: Entity<PopupMenu>,
    _dismiss: Subscription,
}

impl Workspace {
    pub(crate) fn new_tab_button(
        &self,
        id: TabId,
        trigger: TabTrigger,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (button, host, anchor) = match trigger {
            TabTrigger::Strip => (
                ("tab-add", self.group(id)),
                "strip-options",
                if self.settings.tab_bar.bottom {
                    Anchor::BottomLeft
                } else {
                    Anchor::TopLeft
                },
            ),
            TabTrigger::Terminal => (("term-new", id), "terminal-options", Anchor::TopRight),
        };
        let open = self
            .tab_popup
            .as_ref()
            .filter(|p| p.id == id && p.trigger == trigger);
        let showing = open.is_some();
        let key = if self.settings.legacy_pane_keys {
            "Ctrl+Shift+T"
        } else {
            "Ctrl+T"
        };
        let button = Button::new(button)
            .small()
            .ghost()
            .open(showing)
            .aria_expanded(showing)
            .icon(assets::IconName::Plus)
            .accessibility_label(label("tab_new"))
            .tooltip(format!("{}  {}", label("tab_new"), itinavis::shortcut(key)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, _, win, cx| {
                    // An outside press already dismisses an open PopupMenu.
                    win.prevent_default();
                    cx.stop_propagation();
                    if !showing {
                        w.open_tab_menu(id, trigger, None, win, cx);
                    }
                }),
            )
            .on_click(cx.listener(move |w, event, win, cx| {
                if matches!(event, ClickEvent::Keyboard(_)) && !showing {
                    w.open_tab_menu(id, trigger, None, win, cx);
                }
            }));
        let popup = Popup::new((host, id), button)
            .anchor(anchor)
            .offset(px(4.))
            .flex_shrink_0();
        if let Some(open) = open {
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
                    move |d, t| d.top(px(shift * (1. - t))).opacity(t),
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
        // A maximized shell hides the tab strip. Its toolbar has its own plus.
        let trigger = if self.expanded && self.files.get(&id).is_some_and(|s| s.terminal_tab) {
            TabTrigger::Terminal
        } else {
            TabTrigger::Strip
        };
        self.open_tab_menu(id, trigger, split, win, cx);
    }

    fn open_tab_menu(
        &mut self,
        id: TabId,
        trigger: TabTrigger,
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
            trigger,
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
        let files = enabled(Plugin::Files);
        let local = enabled(Plugin::LocalTerminal);
        let servers = menus::Item::Servers.available();
        // Keep the normal four-item popup compact. Without a file browser,
        // direct serial/TCP sessions must remain reachable from the plus.
        let stream = !files && menus::Item::Stream.available();
        let channels = !self.locked(id, cx)
            && slot
                .session
                .as_ref()
                .is_some_and(|s| s.has_ssh_transport() && !s.disconnected());
        let owner = cx.weak_entity();
        Some(PopupMenu::build(win, cx, |menu, win, _| {
            let item = |what, key: &'static str, icon: assets::IconName| {
                let owner = owner.clone();
                PopupMenuItem::element(move |_, _| {
                    div()
                        .id((key, id))
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(label(key))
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
                None => "tab_new",
                Some(SplitAxis::Columns) => "columns",
                Some(SplitAxis::Rows) => "rows",
            };
            menu.accessibility_label(label(title))
                .action_context(previous.unwrap_or_else(|| self.focus.clone()))
                .min_w((win.rem_size() * 14.).min(win.viewport_size().width - px(16.)))
                .scrollable(true)
                .max_h((win.viewport_size().height - px(24.)).max(px(64.)))
                .when(files, |menu| {
                    menu.item(item(Content::Files, "new_files", assets::IconName::Folder))
                        .item(item(
                            Content::Drives,
                            "all_drives",
                            assets::IconName::Monitor,
                        ))
                })
                .when(local, |menu| {
                    menu.item(item(
                        Content::LocalShell,
                        "new_shell",
                        assets::IconName::SquareTerminal,
                    ))
                })
                .when((files || local) && (servers || stream), |menu| {
                    menu.separator()
                })
                .when(stream, |menu| {
                    menu.item(item(
                        Content::Stream,
                        "stream_session",
                        assets::IconName::Terminal,
                    ))
                })
                .when(channels && enabled(Plugin::Sftp), |menu| {
                    menu.item(item(
                        Content::Sftp,
                        "new_sftp",
                        assets::IconName::FolderOpen,
                    ))
                })
                .when(
                    channels && remote::ssh_terminal_available(enabled),
                    |menu| menu.item(item(Content::Ssh, "new_ssh", assets::IconName::Terminal)),
                )
                .when(servers, |menu| {
                    menu.item(item(
                        Content::Servers,
                        "ssh_servers",
                        assets::IconName::Network,
                    ))
                })
        }))
    }

    fn create_view(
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
