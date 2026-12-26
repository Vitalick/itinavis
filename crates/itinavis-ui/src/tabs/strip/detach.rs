//! An unregistered window while the pointer is outside. A quick return
//! invalidates even an in-flight open. Only a successful drop promotes it.
use super::*;

pub(super) struct Detach {
    handle: Cell<Option<AnyWindowHandle>>,
    pointer: Cell<Point<Pixels>>,
    grab: Cell<Point<Pixels>>,
    motion: motion::Motion,
}

impl Detach {
    pub(super) fn handle(&self) -> Option<AnyWindowHandle> {
        self.handle.get()
    }

    fn follow(&self, cx: &mut App) {
        if let Some(window) = self.handle.get() {
            let _ = window.update(cx, |_, win, _| {
                self.motion.place(win, self.pointer.get() - self.grab.get())
            });
        }
    }
}

impl Badge {
    pub(super) fn close_preview(&mut self, cx: &mut App) {
        if let Some(window) = self.detach.take().and_then(|d| d.handle()) {
            let _ = window.update(cx, |_, win, _| win.remove_window());
        }
    }

    pub(super) fn show_preview(
        &mut self,
        position: windows::DesktopDrop,
        win: &Window,
        cx: &mut App,
    ) {
        if let Some(preview) = &self.detach {
            preview.pointer.set(position.pointer);
            preview.follow(cx);
            return;
        }
        let grab = match &self.preview {
            DragPreview::Tabs { owner, .. } => {
                let Some(workspace) = owner.upgrade() else {
                    return;
                };
                position.initial_grab(win.rem_size(), workspace.read(cx).settings.tab_bar.bottom)
            }
            DragPreview::Pane { .. } => point(px(-7.), px(-7.)),
        };
        let (bounds, display) = position.at(grab);
        let state = Rc::new(Detach {
            handle: Cell::new(None),
            pointer: Cell::new(position.pointer),
            grab: Cell::new(grab),
            motion: motion::Motion::default(),
        });
        let pending = Rc::downgrade(&state);
        self.detach = Some(state);
        match &self.preview {
            DragPreview::Tabs {
                owner,
                grabbed,
                group,
                ..
            } => {
                let view = DetachedTabs {
                    owner: owner.clone(),
                    active: *grabbed,
                    group: *group,
                    tabs: cx.global::<DockDrag>().moving.clone(),
                    preview: pending.clone(),
                };
                let mut options = crate::workspace_options(bounds, Some(display));
                options.focus = false;
                open_preview(options, view, pending, cx);
            }
            DragPreview::Pane { title, icons } => {
                let rem = win.rem_size();
                let bounds = Bounds::new(position.pointer - grab, size(rem * 6.5, rem * 3.));
                let options = gpui_kit::WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    display_id: Some(display),
                    titlebar: None,
                    focus: false,
                    kind: gpui_kit::WindowKind::PopUp,
                    is_resizable: false,
                    is_minimizable: false,
                    ..Default::default()
                };
                let view = DetachedPane {
                    title: title.clone(),
                    icons: icons.clone(),
                };
                open_preview(options, view, pending, cx);
            }
        }
    }
}

struct DetachedPane {
    title: String,
    icons: Vec<assets::IconName>,
}

impl Render for DetachedPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(drag_preview::pane_miniature(&self.title, &self.icons, cx))
    }
}

fn open_preview<V: Render>(
    options: gpui_kit::WindowOptions,
    view: V,
    pending: std::rc::Weak<Detach>,
    cx: &mut App,
) {
    let open = gpui_kit::open_window(options, cx, move |_, cx| cx.new(|_| view));
    cx.spawn(async move |cx| {
        if let Ok((window, _)) = open.await {
            cx.update(|cx| {
                if let Some(preview) = pending.upgrade() {
                    preview.handle.set(Some(window));
                    preview.follow(cx);
                } else {
                    let _ = window.update(cx, |_, win, _| win.remove_window());
                }
            });
        }
    })
    .detach();
}

struct DetachedTabs {
    owner: WeakEntity<Workspace>,
    group: PaneId,
    active: TabId,
    tabs: Vec<TabId>,
    preview: std::rc::Weak<Detach>,
}

impl Render for DetachedTabs {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .overflow_hidden();
        let state = self.preview.clone();

        let content = self.owner.update(cx, |w, cx| {
            let slot = w.files.get(&self.active)?;
            if !w.groups.contains_key(&self.group)
                || self.tabs.iter().any(|id| !w.files.contains_key(id))
            {
                return None;
            }
            let room = (win.viewport_size().width - win.rem_size() * 12.).max(px(1.));
            let width = (room / self.tabs.len() as f32 - TAB_GAP)
                .clamp(win.rem_size() * FIXED_WIDTH, win.rem_size() * 14.);
            let count = (room / (width + TAB_GAP)).floor().max(1.) as usize;
            let index = self.tabs.iter().position(|&id| id == self.active)?;
            let start = (index + 1).saturating_sub(count);
            let strip = div()
                .on_children_prepainted(move |children, win, cx| {
                    // The numbered grip comes first. Measure the actual tab,
                    // including any sidebar, toolbar and bottom strip offsets.
                    if let Some(tab) = children.get(1 + index - start)
                        && let Some(state) = state.upgrade()
                    {
                        let mut grab = tab.center();
                        grab.y += win.bounds().size.height - win.viewport_size().height;
                        if state.grab.replace(grab) != grab {
                            let preview = Rc::downgrade(&state);
                            cx.defer(move |cx| {
                                if let Some(state) = preview.upgrade() {
                                    state.follow(cx);
                                }
                            });
                        }
                    }
                })
                .id("detached-strip")
                .test_support()
                .h_10()
                .px_1()
                .flex_none()
                .flex()
                .items_center()
                .gap(TAB_GAP)
                .bg(cx.theme().tab_bar)
                .child(
                    div()
                        .w_5()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .items_center()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("1")
                        .child(
                            Icon::new(assets::IconName::GripHorizontal)
                                .xsmall()
                                .text_color(cx.theme().muted_foreground),
                        ),
                )
                .children(self.tabs.iter().skip(start).take(count).map(|&id| {
                    let active = id == self.active;
                    let view = TabView {
                        width,
                        slot_width: Some(width),
                        compact: false,
                        dx: px(0.),
                        preview: true,
                        vacated: false,
                        marked: self.tabs.len() > 1,
                        selected: active,
                        focused: active,
                        lift: if active { 1. } else { 0. },
                    };
                    w.render_tab(self.group, id, view, TabLayout::Floating, win, cx)
                }))
                .child(w.new_tab_button(self.active, cx))
                .child(div().flex_1())
                .child(Icon::new(IconName::ChevronDown).small());
            let body = if let Some(resume) = &slot.resume {
                resume.view(self.active, slot.resume_state.get(), cx)
            } else if slot.terminal_tab {
                let display = slot.shell.as_ref()?.read(cx).drag_preview(win, cx);
                w.terminal_tab_frame(self.active, display, cx)
            } else {
                slot.pane.clone().into_any_element()
            };
            let panel = div()
                .id("detached-content")
                .test_support()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(body);
            let pane = div()
                .flex()
                .size_full()
                .min_w_0()
                .min_h_0()
                .when(w.settings.tab_bar.bottom, |d| d.flex_col_reverse())
                .when(!w.settings.tab_bar.bottom, |d| d.flex_col())
                .child(strip)
                .child(panel);
            let area = div()
                .flex()
                .flex_col()
                .size_full()
                .min_h_0()
                .min_w_0()
                .child(div().flex_1().min_h_0().child(pane))
                .when(w.settings.command, |d| {
                    d.child(w.preview_command_bar(self.active, cx))
                });
            let body = w.with_servers(area.into_any_element(), win, cx);
            let header = w.window_header(root, win, cx);
            let page = header.child(div().flex().flex_1().min_h_0().min_w_0().child(body));
            Some(w.window_footer(page, win, cx))
        });
        div()
            .id("detached-tabs")
            .test_support()
            .size_full()
            .children(content.ok().flatten())
    }
}
