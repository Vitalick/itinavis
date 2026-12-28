//! An empty window is a drop target. It owns no hidden file or terminal tabs.
use super::*;
use crate::menus::Item;
use gpui_kit::component::Icon;
use itinavis_ui_components::ButtonCustomVariant;

#[derive(Clone, Copy)]
enum Start {
    Files,
    Computer,
    Terminal,
    Servers,
    Reopen,
}

impl Start {
    fn available(self) -> bool {
        match self {
            Self::Files | Self::Computer => Item::Computer,
            Self::Terminal => Item::LocalShell,
            Self::Servers => Item::Servers,
            Self::Reopen => Item::Reopen,
        }
        .available()
    }

    fn default_action() -> Option<Self> {
        [Self::Files, Self::Terminal, Self::Servers]
            .into_iter()
            .find(|action| action.available())
    }
}

impl Workspace {
    pub(crate) fn reset_empty_window(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.cancel_dispatch(cx);
        self.start_page = None;
        self.groups.clear();
        self.recent.clear();
        self.ratios.clear();
        self.active = 0;
        self.layout = Layout::Pane(0);
        self.preview = None;
        self.tab_popup = None;
        self.menus = Default::default();
        self.linked = None;
        self.solo = false;
        self.expanded = false;
        self.mode = view::WorkMode::Files;
        win.focus(&self.focus, cx);
        cx.notify();
    }

    fn start_tab(&mut self, action: Start, win: &mut Window, cx: &mut Context<Self>) {
        if !self.files.is_empty() || !action.available() {
            return;
        }
        match action {
            Start::Servers => self.toggle_servers(win, cx),
            Start::Files | Start::Computer => {
                self.first_tab(self.local.clone(), win, cx);
                if matches!(action, Start::Computer) {
                    self.update_pane(cx, FilePane::show_computer);
                }
            }
            Start::Reopen => self.reopen_tab(win, cx),
            Start::Terminal => {
                // The normal local launcher replaces a waiting terminal slot
                // in place, keeping the window at exactly one tab.
                self.first_tab(remote::channels::terminal_location(), win, cx);
                let id = self.active;
                let slot = self.files.get_mut(&id).unwrap();
                slot.resume = Some(Resume::Local {
                    program: label("tabs.new_tab.shell"),
                    folder: Some(self.local.path.clone()),
                    emulation: Default::default(),
                    missing: false,
                });
                self.new_local_shell(id, None, win, cx);
            }
        }
    }

    pub(crate) fn first_tab(&mut self, folder: Location, win: &mut Window, cx: &mut Context<Self>) {
        if !self.files.is_empty() {
            return;
        }
        self.start_page = None;
        let id = self.next_id;
        self.next_id += 1;
        self.layout = Layout::Pane(id);
        self.groups.insert(id, Group::new(id));
        self.add_files(id, folder, win, cx);
        self.select_tab(id, win, cx);
    }

    pub(crate) fn empty_window(
        &self,
        aura: Option<Arc<RenderImage>>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let narrow = win.viewport_size().width < win.rem_size() * 58.;
        let (ink, hover, pressed) = menus::menu_button_colors(cx.theme());
        let variant = ButtonCustomVariant::new(cx)
            .foreground(ink)
            .hover(hover)
            .active(pressed);
        let transfers = Item::Transfers.available();
        let button = |action| {
            let (id, icon, key, shortcut) = match action {
                Start::Files => (
                    "empty-files",
                    assets::IconName::Folder,
                    "tabs.new_tab.files",
                    "Ctrl+T",
                ),
                Start::Computer => (
                    "empty-computer",
                    assets::IconName::Monitor,
                    "drives.all",
                    "",
                ),
                Start::Terminal => (
                    "empty-terminal",
                    assets::IconName::SquareTerminal,
                    "tabs.new_tab.shell",
                    "Ctrl+Alt+P",
                ),
                Start::Servers => (
                    "empty-servers",
                    assets::IconName::Network,
                    "ssh.sidebar.servers",
                    "Ctrl+N",
                ),
                Start::Reopen => (
                    "empty-reopen",
                    assets::IconName::Undo2,
                    "tabs.reopen",
                    "Ctrl+Alt+T",
                ),
            };
            let title = label(key);
            Button::new(id)
                .occlude()
                .w_full()
                .h_9()
                .icon(icon)
                .accessibility_label(title.clone())
                .child(div().flex_1().min_w_0().truncate().child(title))
                .when(!shortcut.is_empty(), |b| {
                    b.child(
                        div()
                            .px_1p5()
                            .rounded_sm()
                            .border_1()
                            .border_color(cx.theme().border.opacity(0.58))
                            .bg(cx.theme().button_active.opacity(0.68))
                            .text_xs()
                            .child(itinavis::shortcut(shortcut)),
                    )
                })
                .on_click(cx.listener(move |w, _, win, cx| w.start_tab(action, win, cx)))
        };
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus)
            .map(|root| self.window_tab_events(root, cx))
            .when_some(aura, |root, image| {
                root.child(
                    img(image)
                        .object_fit(ObjectFit::Fill)
                        .id("workspace-aura")
                        .test_support()
                        .absolute()
                        .inset_0()
                        .size_full(),
                )
            })
            .capture_key_down(cx.listener(Self::focus_list_filter))
            .on_key_down(cx.listener(|w, event: &KeyDownEvent, win, cx| {
                let key = &event.keystroke;
                let m = key.modifiers;
                if win.has_active_dialog(cx) {
                    return;
                }
                if let Some(item) = Item::connection_shortcut(key) {
                    w.perform(item, win, cx);
                    win.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                let command = m.platform && cx.platform_info().is_mac() && !m.control;
                let new_window = command && key.key == "n" && !m.shift && !m.alt;
                match (
                    key.key.as_str(),
                    m.control || command,
                    m.shift,
                    m.alt,
                    m.platform && !command,
                ) {
                    ("escape", false, false, false, false) if w.dismiss_operations() => {
                        win.focus(&w.focus, cx);
                        cx.notify();
                    }
                    ("j", true, false, false, false) if Item::Transfers.available() => {
                        w.toggle_transfers(cx)
                    }
                    (",", true, false, false, false) => w.preferences(win, cx),
                    ("o", true, false, false, false) if Start::Files.available() => {
                        w.pick_start_folder(win, cx)
                    }
                    ("n", true, false, true, false) if !command => w.new_window(None, win, cx),
                    _ if new_window => w.new_window(None, win, cx),
                    ("s", true, false, true, false) if command => {
                        w.start_tab(Start::Servers, win, cx)
                    }
                    ("n", true, false, false, false) => w.start_tab(Start::Servers, win, cx),
                    ("p", true, false, true, false) => w.start_tab(Start::Terminal, win, cx),
                    ("t", true, false, false, false) => {
                        if let Some(action) = Start::default_action() {
                            w.start_tab(action, win, cx);
                        } else if Item::Stream.available() {
                            w.stream_dialog(w.active, win, cx);
                        } else {
                            w.show_plugins(win, cx);
                        }
                    }
                    ("t", true, true, false, false) => w.start_tab(Start::Reopen, win, cx),
                    ("t", true, false, true, false) if !command => {
                        w.start_tab(Start::Reopen, win, cx)
                    }
                    _ => return,
                }
                win.prevent_default();
                cx.stop_propagation();
            }))
            .child(
                self.title_row(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .h_7()
                        .flex_shrink_0()
                        .px_1()
                        .bg(cx.theme().title_bar)
                        .child(
                            Button::new("empty-plugins")
                                .occlude()
                                .small()
                                .compact()
                                .custom(variant)
                                .label(label("plugins.status"))
                                .on_click(cx.listener(|w, _, win, cx| w.show_plugins(win, cx))),
                        )
                        .child(self.window_actions(narrow, cx)),
                    win,
                    cx,
                ),
            )
            .child(
                div()
                    .id("empty-window")
                    .test_support()
                    .aria_label(label("window.empty"))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p_4()
                    .when(
                        !itinavis_plugins::enabled(itinavis_plugins::Plugin::Files),
                        |d| {
                            d.child(div().text_color(cx.theme().danger).child(format!(
                                "{} {}",
                                label("snapshot.plugin_required"),
                                itinavis_plugins::Plugin::Files.id()
                            )))
                        },
                    )
                    .map(|body| {
                        let actions = div()
                            .w_full()
                            .max_w(rems(24.))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(
                                [
                                    Start::Files,
                                    Start::Computer,
                                    Start::Terminal,
                                    Start::Servers,
                                ]
                                .into_iter()
                                .filter(|action| action.available())
                                .map(&button),
                            )
                            .when(Item::Connect.available(), |d| {
                                d.child(self.home_host_row(cx))
                            })
                            .when_some(
                                self.closed.front().filter(|_| Start::Reopen.available()),
                                |d, tab| {
                                    d.child(
                                        button(Start::Reopen)
                                            .tooltip(tab.path.display().to_string()),
                                    )
                                },
                            );
                        if let Some(page) = &self.start_page {
                            return body.child(self.start_content(page, actions, win, cx));
                        }
                        body.child(
                            Icon::new(assets::IconName::PanelsTopLeft)
                                .large()
                                .text_color(cx.theme().primary),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(label("window.drop_tab")),
                        )
                        .child(actions)
                    })
                    .when_some(self.notice.clone(), |d, message| {
                        d.child(
                            div()
                                .max_w_full()
                                .text_sm()
                                .text_color(cx.theme().danger)
                                .child(message),
                        )
                    })
                    .map(|body| self.with_servers(body.size_full().into_any_element(), win, cx)),
            )
            .when(transfers, |root| root.children(self.operations_panel(cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Item, LocalFiles, Location, Workspace, bind_keys};
    use gpui_kit::{AppContext, TestAppContext, component::WindowExt, test::TestWindowExt};
    use itinavis_files_ui::{FileDesign, FileLayout};
    use itinavis_plugins::{Plugin, enabled};

    #[gpui_kit::test]
    async fn empty_window_offers_installed_modules_and_preferences(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: dir.path().to_owned(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::init_workspace(folder, true, true, win, cx))
                })
            })
            .await
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.activate_window();
            win.render_frame(cx);
            for (id, available) in [
                ("empty-files", enabled(Plugin::Files)),
                ("empty-computer", enabled(Plugin::Files)),
                ("empty-terminal", enabled(Plugin::LocalTerminal)),
                ("empty-ssh", Item::Connect.available()),
                ("empty-servers", Item::Servers.available()),
                ("empty-stream", false),
                ("enter-host", Item::EnterHost.available()),
                ("operations", enabled(Plugin::Transfers)),
                ("empty-plugins", true),
                ("empty-settings", true),
            ] {
                assert_eq!(win.try_find(id).is_some(), available, "{id}");
            }
            if Item::Connect.available() && !Item::EnterHost.available() {
                win.click("empty-ssh", cx);
                win.render_frame(cx);
                assert_eq!(win.find("quick-protocol").label(), Some("Serial"));
                assert!(win.find("stream.speed").visible());
                assert!(win.try_find("ssh.host").is_none());
                assert!(workspace.read(cx).files.is_empty());
                win.click("cancel", cx);
                win.render_frame(cx);
            }
            win.click("empty-settings", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.has_active_dialog(cx));
            assert!(win.find("plugins.status").visible());
            assert!(workspace.read(cx).files.is_empty());
            win.click("plugins.status", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("plugins-page").visible());
            assert!(win.find("settings-search").visible());
            assert!(win.find("plugins.builtins").visible());
            win.click("plugins-filter", cx);
            win.input("filesystem-sftp", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("plugin-row-files").is_none());
            assert!(win.find("plugin-row-sftp").visible());
            win.click("cancel", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx));
            assert!(win.try_find("plugins-page").is_none());
            assert!(workspace.read(cx).files.is_empty());
            win.click("empty-plugins", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("plugins-page").visible());
            assert!(win.find("settings-search").visible());
            assert!(win.find("cancel").visible());
            assert!(win.find("apply").visible());
            assert!(win.find("ok").visible());
            assert!(win.try_find("plugins.options").is_none());
            win.click("plugins-filter", cx);
            win.input("viewer-image", cx);
        })
        .unwrap();
        cx.run_until_parked();
        if !enabled(Plugin::Image) {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.find("plugin-row-image").visible());
                assert!(win.try_find("plugin-configure-image").is_none());
                assert_eq!(win.find("plugins-filter").value(), Some("viewer-image"));
                win.click("cancel", cx);
            })
            .unwrap();
            cx.run_until_parked();
        } else {
            let before = itinavis_plugins::settings().unwrap();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.click("settings-search", cx);
                win.input(&itinavis::label("plugins.status"), cx);
                win.render_frame(cx);
                assert!(win.find("settings-plugin-image").visible());
                assert!(win.try_find("settings-plugin-sftp").is_none());
                win.click("settings-toggle-plugins", cx);
                win.render_frame(cx);
                assert!(win.try_find("settings-plugin-image").is_none());
                win.click("plugin-configure-image", cx);
                win.render_frame(cx);
                assert!(win.find("plugin-options-page").visible());
                assert_eq!(win.find("settings-plugin-image").checked(), Some(true));
                win.click("plugin-option-image/auto_orientation", cx);
                win.render_frame(cx);
                win.within("settings-search").click("clean", cx);
                win.render_frame(cx);
                win.click("settings-search", cx);
                win.input(&itinavis::label("plugins.options"), cx);
                win.render_frame(cx);
                win.click("plugins-back", cx);
                win.render_frame(cx);
                assert!(win.find("plugin-row-image").visible());
                assert_eq!(win.find("plugins-filter").value(), Some("viewer-image"));
                win.click("cancel", cx);
            })
            .unwrap();
            cx.run_until_parked();
            assert_eq!(itinavis_plugins::settings().unwrap(), before);
        }
    }

    #[gpui_kit::test]
    async fn mac_reopens_folders_in_the_active_pane_across_layouts(cx: &mut TestAppContext) {
        check_reopen(
            cx,
            gpui_kit::OperatingSystem::Mac,
            "cmd-shift-t",
            "cmd-alt-t",
        )
        .await;
    }

    #[gpui_kit::test]
    async fn windows_reopens_folders_in_the_active_pane(cx: &mut TestAppContext) {
        check_reopen(
            cx,
            gpui_kit::OperatingSystem::Windows,
            "ctrl-alt-t",
            "ctrl-shift-t",
        )
        .await;
    }

    #[gpui_kit::test]
    async fn linux_reopens_folders_in_the_active_pane(cx: &mut TestAppContext) {
        check_reopen(
            cx,
            gpui_kit::OperatingSystem::Linux,
            "ctrl-alt-t",
            "ctrl-shift-t",
        )
        .await;
    }

    async fn check_reopen(
        cx: &mut TestAppContext,
        os: gpui_kit::OperatingSystem,
        reopen: &str,
        split: &str,
    ) {
        cx.set_platform_info(gpui_kit::PlatformInfo {
            os,
            target: gpui_kit::PlatformTarget::Native,
        });
        let dir = tempfile::tempdir().unwrap();
        let paths = ["A", "B", "C"].map(|name| dir.path().join(name));
        for path in &paths {
            std::fs::create_dir(path).unwrap();
        }
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: dir.path().into(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::init_workspace(folder, true, true, win, cx))
                })
            })
            .await
            .unwrap();
        cx.update_window(window, |_, win, cx| {
            win.activate_window();
            workspace.update(cx, |w, cx| {
                w.settings.legacy_pane_keys = false;
                w.first_tab(w.local.at(paths[0].clone()), win, cx);
                for path in &paths[1..] {
                    w.create_tab(w.active, Some(w.local.at(path.clone())), win, cx);
                }
                for id in w.groups[&w.group(w.active)].tabs.clone() {
                    w.close_tab(id, win, cx);
                }
                assert!(w.files.is_empty());
            });
        })
        .unwrap();
        let press = |key, cx: &mut TestAppContext| {
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.press(key, cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        for (index, expected) in [2, 1, 0, 0].into_iter().enumerate() {
            press(reopen, cx);
            cx.update(|cx| {
                let w = workspace.read(cx);
                assert_eq!(w.active_pane(cx).folder().path, paths[expected]);
                assert_eq!(w.groups.len(), 1);
                assert_eq!(w.files.len(), (index + 1).min(3));
                assert_eq!(w.closed.len(), expected);
            });
        }
        press(split, cx);
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                assert_eq!(w.groups.len(), 2);
                w.settings.legacy_pane_keys = true;
                for path in &paths[1..] {
                    w.create_tab(w.active, Some(w.local.at(path.clone())), win, cx);
                    w.close_tab(w.active, win, cx);
                }
                w.perform(Item::Reopen, win, cx);
                assert_eq!(w.active_pane(cx).folder().path, paths[2]);
            });
        })
        .unwrap();
        press(reopen, cx);
        cx.update(|cx| {
            let w = workspace.read(cx);
            assert_eq!(w.active_pane(cx).folder().path, paths[1]);
            assert_eq!(w.groups.len(), 2);
            assert_eq!(w.groups[&w.group(w.active)].tabs.len(), 3);
            assert!(w.closed.is_empty());
        });
    }

    #[gpui_kit::test]
    async fn empty_window_starts_only_the_requested_tab_and_keeps_undo(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: dir.path().to_owned(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(true);
                bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::init_workspace(folder, true, true, win, cx))
                })
            })
            .await
            .unwrap();
        cx.update_window(window, |_, win, _| win.activate_window())
            .unwrap();

        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find("operations").visible());
            win.press("ctrl-j", cx);
            win.render_frame(cx);
            assert!(win.find("hide-ops").visible());
            win.press("escape", cx);
            win.render_frame(cx);
            assert!(win.try_find("hide-ops").is_none());
            win.click("operations", cx);
            win.render_frame(cx);
            assert!(win.find("hide-ops").visible());
            win.click("hide-ops", cx);
            win.render_frame(cx);
            assert!(win.try_find("hide-ops").is_none());
            assert!(workspace.read(cx).files.is_empty());
        })
        .unwrap();

        for (index, key) in ["ctrl-t", "ctrl-shift-t", "ctrl-alt-t"]
            .into_iter()
            .enumerate()
        {
            cx.run_until_parked();
            let id = cx
                .update_window(window, |_, win, cx| {
                    win.render_frame(cx);
                    let w = workspace.read(cx);
                    assert!(w.files.is_empty() && w.groups.is_empty() && w.recent.is_empty());
                    assert!(w.focus.is_focused(win));
                    assert!(win.find("empty-window").visible());
                    assert!(win.find("empty-terminal").visible());
                    assert!(win.find("window-new").visible());
                    assert_eq!(win.try_find("empty-reopen").is_some(), index != 0);
                    let next = w.next_id;
                    win.press(key, cx);
                    next
                })
                .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.try_find("empty-window").is_none());
                workspace.update(cx, |w, cx| {
                    assert_eq!(w.active, id);
                    assert_eq!(w.files.len(), 1);
                    assert_eq!(w.active_pane(cx).folder().path, dir.path());
                    assert!(w.closed.is_empty());
                    if index == 0 {
                        w.update_pane(cx, |p, cx| {
                            p.set_design(Some(FileDesign::Finder), cx);
                            p.set_layout(FileLayout::LargeIcons, cx);
                        });
                    } else {
                        assert_eq!(w.active_pane(cx).layout(), FileLayout::LargeIcons);
                        assert_eq!(
                            w.active_pane(cx).design_override(),
                            Some(FileDesign::Finder)
                        );
                    }
                    w.close_tab(id, win, cx);
                    assert_eq!(w.next_id, id + 1);
                });
            })
            .unwrap();
        }
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("empty-computer", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let w = workspace.read(cx);
            assert_eq!(w.files.len(), 1);
            assert!(w.active_pane(cx).is_computer());
        });
    }
}
