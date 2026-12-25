//! An unregistered window while the pointer is outside. A quick return
//! invalidates even an in-flight open. Only a successful drop promotes it.
use super::*;

pub(super) struct Detach {
    handle: Cell<Option<AnyWindowHandle>>,
    origin: Cell<Point<Pixels>>,
    motion: motion::Motion,
}

impl Detach {
    pub(super) fn handle(&self) -> Option<AnyWindowHandle> {
        self.handle.get()
    }

    fn follow(&self, cx: &mut App) {
        if let Some(window) = self.handle.get() {
            let _ = window.update(cx, |_, win, _| self.motion.place(win, self.origin.get()));
        }
    }
}

impl Badge {
    pub(super) fn close_preview(&mut self, cx: &mut App) {
        if let Some(window) = self.detach.take().and_then(|d| d.handle()) {
            let _ = window.update(cx, |_, win, _| win.remove_window());
        }
    }

    pub(super) fn show_preview(&mut self, position: (WindowBounds, DisplayId), cx: &mut App) {
        let DragPreview::Tabs {
            owner,
            grabbed,
            group,
            ..
        } = &self.preview
        else {
            return;
        };
        let (bounds, display) = position;
        let origin = bounds.get_bounds().origin;
        if let Some(preview) = &self.detach {
            preview.origin.set(origin);
            preview.follow(cx);
            return;
        }
        let tabs = cx.global::<DockDrag>().moving.clone();
        let view = DetachedTabs {
            owner: owner.clone(),
            active: *grabbed,
            group: *group,
            tabs,
        };
        let state = Rc::new(Detach {
            handle: Cell::new(None),
            origin: Cell::new(origin),
            motion: motion::Motion::default(),
        });
        let pending = Rc::downgrade(&state);
        self.detach = Some(state);
        let mut options = crate::workspace_options(bounds, Some(display));
        options.focus = false;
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
}

struct DetachedTabs {
    owner: WeakEntity<Workspace>,
    group: PaneId,
    active: TabId,
    tabs: Vec<TabId>,
}

impl Render for DetachedTabs {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .id("detached-tabs")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .overflow_hidden();
        let content = self.owner.update(cx, |w, cx| {
            let slot = w.files.get(&self.active)?;
            if !w.groups.contains_key(&self.group)
                || self.tabs.iter().any(|id| !w.files.contains_key(id))
            {
                return None;
            }
            let width = ((win.viewport_size().width - px(16.)) / self.tabs.len() as f32 - TAB_GAP)
                .clamp(win.rem_size() * FIXED_WIDTH, win.rem_size() * 14.);
            let count = ((win.viewport_size().width - px(16.)) / (width + TAB_GAP))
                .floor()
                .max(1.) as usize;
            let index = self.tabs.iter().position(|&id| id == self.active)?;
            let start = (index + 1).saturating_sub(count);
            let strip = div()
                .h_10()
                .px_2()
                .flex_none()
                .flex()
                .items_end()
                .gap(TAB_GAP)
                .bg(cx.theme().tab_bar)
                .children(self.tabs.iter().skip(start).take(count).map(|&id| {
                    let active = id == self.active;
                    let face = TabFace {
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
                    w.tab_button(self.group, id, face, TabLayout::Floating, win, cx)
                }));
            let body = if let Some(resume) = &slot.resume {
                resume.view(self.active, slot.resume_state.get(), cx)
            } else if slot.terminal_tab {
                slot.shell
                    .as_ref()?
                    .read(cx)
                    .drag_preview(win, cx)
                    .into_any_element()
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
            Some(
                div()
                    .flex()
                    .size_full()
                    .when(w.settings.tab_bar.bottom, |d| d.flex_col_reverse())
                    .when(!w.settings.tab_bar.bottom, |d| d.flex_col())
                    .child(strip)
                    .child(panel),
            )
        });
        if let Ok(Some(content)) = content {
            root = root.child(content);
        }
        root
    }
}
