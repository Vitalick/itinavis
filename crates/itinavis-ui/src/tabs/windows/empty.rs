//! An empty window is a drop target. It owns no hidden file or terminal tabs.
use super::*;
use gpui_kit::component::{Icon, button::ButtonCustomVariant};

#[derive(Clone, Copy)]
enum Start {
    Files,
    Computer,
    Terminal,
    Reopen,
}

impl Workspace {
    pub(crate) fn reset_empty_window(&mut self, win: &mut Window, cx: &mut Context<Self>) {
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
        if !self.files.is_empty() {
            return;
        }
        let folder = match action {
            Start::Files | Start::Computer => self.local.clone(),
            Start::Reopen => {
                let Some(path) = self.closed.pop_front() else {
                    return;
                };
                self.local.at(path)
            }
            Start::Terminal => remote::channels::terminal_location(),
        };
        let id = self.next_id;
        self.next_id += 1;
        self.layout = Layout::Pane(id);
        self.groups.insert(id, Group::new(id));
        self.add_files(id, folder, win, cx);
        self.select_tab(id, win, cx);
        match action {
            Start::Computer => self.update_pane(cx, FilePane::show_computer),
            Start::Terminal => {
                // The normal local launcher replaces a waiting terminal slot
                // in place, keeping the window at exactly one tab.
                let slot = self.files.get_mut(&id).unwrap();
                slot.resume = Some(Resume::Local {
                    program: label("new_shell"),
                    folder: Some(self.local.path.clone()),
                    emulation: Default::default(),
                    missing: false,
                });
                self.new_local_shell(id, None, win, cx);
            }
            Start::Files | Start::Reopen => {}
        }
    }

    pub(crate) fn window_button(
        &self,
        narrow: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (ink, hover, pressed) = menus::menu_button_colors(cx.theme());
        let title = label("window_new");
        Button::new("window-new")
            .custom(
                ButtonCustomVariant::new(cx)
                    .foreground(ink)
                    .hover(hover)
                    .active(pressed),
            )
            .small()
            .compact()
            .icon(assets::IconName::CopyPlus)
            .when(!narrow, |b| b.label(title.clone()))
            .accessibility_label(title.clone())
            .tooltip(format!("{title}  Ctrl+Alt+N"))
            .on_click(cx.listener(|w, _, win, cx| w.new_window(None, win, cx)))
    }

    pub(crate) fn empty_window(
        &self,
        aura: Option<Arc<RenderImage>>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let narrow = win.viewport_size().width < win.rem_size() * 58.;
        let (ink, hover, pressed) = menus::menu_button_colors(cx.theme());
        let button = |action| {
            let (id, icon, key, shortcut) = match action {
                Start::Files => (
                    "empty-files",
                    assets::IconName::Folder,
                    "new_files",
                    "Ctrl+T",
                ),
                Start::Computer => (
                    "empty-computer",
                    assets::IconName::Monitor,
                    "all_drives",
                    "",
                ),
                Start::Terminal => (
                    "empty-terminal",
                    assets::IconName::SquareTerminal,
                    "new_shell",
                    "",
                ),
                Start::Reopen => (
                    "empty-reopen",
                    assets::IconName::Undo2,
                    "tab_reopen",
                    "Ctrl+Alt+T",
                ),
            };
            let title = label(key);
            Button::new(id)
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
                            .child(shortcut),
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
            .on_key_down(cx.listener(|w, event: &KeyDownEvent, win, cx| {
                let key = &event.keystroke;
                let m = key.modifiers;
                if win.has_active_dialog(cx) {
                    return;
                }
                match (key.key.as_str(), m.control, m.shift, m.alt, m.platform) {
                    ("escape", false, false, false, false) if w.dismiss_operations() => {
                        win.focus(&w.focus, cx);
                        cx.notify();
                    }
                    ("j", true, false, false, false) => w.toggle_transfers(cx),
                    ("n", true, false, true, false) => w.new_window(None, win, cx),
                    ("t", true, false, false, false) => w.start_tab(Start::Files, win, cx),
                    ("t", true, true, false, false) | ("t", true, false, true, false) => {
                        w.start_tab(Start::Reopen, win, cx)
                    }
                    _ => return,
                }
                win.prevent_default();
                cx.stop_propagation();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .h_7()
                    .flex_shrink_0()
                    .px_1()
                    .bg(cx.theme().title_bar)
                    .child(
                        self.operations_button(cx).compact().custom(
                            ButtonCustomVariant::new(cx)
                                .foreground(ink)
                                .hover(hover)
                                .active(pressed),
                        ),
                    )
                    .child(self.window_button(narrow, cx)),
            )
            .child(
                div()
                    .id("empty-window")
                    .test_support()
                    .aria_label(label("window_empty"))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p_4()
                    .child(
                        Icon::new(assets::IconName::PanelsTopLeft)
                            .large()
                            .text_color(cx.theme().primary),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(label("window_drop_tab")),
                    )
                    .child(
                        div()
                            .w_full()
                            .max_w(rems(24.))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(button(Start::Files))
                            .child(button(Start::Computer))
                            .child(button(Start::Terminal))
                            .when_some(self.closed.front(), |d, path| {
                                d.child(button(Start::Reopen).tooltip(path.display().to_string()))
                            }),
                    )
                    .when_some(self.notice.clone(), |d, message| {
                        d.child(
                            div()
                                .max_w_full()
                                .text_sm()
                                .text_color(cx.theme().danger)
                                .child(message),
                        )
                    }),
            )
            .children(self.operations_panel(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, LocalFiles, Location, Workspace, bind_keys};
    use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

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
