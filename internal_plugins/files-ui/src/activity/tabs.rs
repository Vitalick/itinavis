//! A workspace can own several simultaneous scans and searches. Tabs keep
//! the original entity alive, including its cursor, query and partial results.
use super::*;
use gpui_kit::component::Selectable;
use std::cell::Cell;

pub(super) struct Deck {
    selected: Cell<Option<EntityId>>,
    workspace: FocusHandle,
}

impl Activities {
    /// File panes keep the same identity when dragged into another native
    /// window. Move the actual jobs, including any in-flight work, with them.
    pub fn adopt_pane(&self, pane: &Entity<FilePane>, win: &mut Window, cx: &mut App) {
        let previous = pane.read(cx).activities.clone();
        if Rc::ptr_eq(&previous.0, &self.0) {
            return;
        }
        self.cancel_reveal(cx);
        let mut destination = self.0.borrow_mut();
        previous.0.borrow_mut().retain(|job| {
            let source = match job {
                Job::Search(s) => s.read(cx).pane.entity_id(),
                Job::Space(s) => {
                    let view = s.read(cx);
                    view.host.as_ref().unwrap_or(&view.pane).entity_id()
                }
            };
            if source != pane.entity_id() {
                return true;
            }
            if let Some(deck) = &previous.1
                && deck.selected.get() == Some(job.id())
            {
                deck.selected.set(None);
            }
            match job {
                Job::Search(s) => s.update(cx, |s, cx| s.rebind(win, cx)),
                Job::Space(s) => s.update(cx, SpaceAnalysis::cancel_reveal),
            }
            destination.push(job.clone());
            false
        });
        drop(destination);
        if let Some(deck) = &self.1 {
            deck.selected.set(None);
        }
        pane.update(cx, |p, _| p.set_activities(self.clone()));
    }

    pub fn tabbed(workspace: FocusHandle) -> Self {
        Self(
            Default::default(),
            Some(Rc::new(Deck {
                selected: Cell::new(None),
                workspace,
            })),
        )
    }

    pub(crate) fn in_tabs(&self) -> bool {
        self.1.is_some()
    }

    pub(super) fn activate(&self, job: &Job, win: &mut Window, cx: &mut App) {
        let Some(deck) = &self.1 else { return };
        if let Job::Space(space) = job
            && let Some(host) = space.read(cx).host.clone()
        {
            deck.selected.set(None);
            let _ = host.update(cx, |_, cx| cx.emit(PaneEvent::Reveal));
            win.refresh();
            return;
        }
        if self.selected() != Some(job.id()) {
            self.cancel_reveal(cx);
        }
        deck.selected.set(Some(job.id()));
        win.refresh();
        let jobs = self.clone();
        let next = job.clone();
        win.defer(cx, move |win, cx| {
            if jobs.selected() != Some(next.id()) {
                return;
            }
            match next {
                Job::Search(s) => s.update(cx, |s, cx| s.focus(win, cx)),
                Job::Space(s) => s.focus_handle(cx).focus(win, cx),
            }
        });
    }

    fn selected(&self) -> Option<EntityId> {
        self.1.as_ref()?.selected.get()
    }

    pub(crate) fn showing(&self, id: EntityId) -> bool {
        !self.in_tabs() || self.selected() == Some(id)
    }

    fn cancel_reveal(&self, cx: &mut App) {
        let Some(id) = self.selected() else { return };
        if let Some(Job::Space(s)) = self.0.borrow().iter().find(|job| job.id() == id) {
            s.update(cx, SpaceAnalysis::cancel_reveal);
        }
    }

    fn hide(&self, win: &mut Window, cx: &mut App) {
        self.cancel_reveal(cx);
        self.reveal_origin(win, cx);
    }

    pub(crate) fn reveal_origin(&self, win: &mut Window, cx: &mut App) {
        if let Some(deck) = &self.1 {
            deck.selected.set(None);
            win.focus(&deck.workspace, cx);
            win.refresh();
        } else {
            win.close_dialog(cx);
        }
    }

    fn dismiss(&self, id: EntityId, close: bool, win: &mut Window, cx: &mut App) {
        if close {
            self.0.borrow_mut().retain(|j| j.id() != id);
        }
        self.hide(win, cx);
    }

    fn next(&self, reverse: bool, win: &mut Window, cx: &mut App) {
        let jobs = self.0.borrow();
        let current = jobs.iter().position(|j| Some(j.id()) == self.selected());
        let next = match current {
            Some(i) if reverse => i.checked_sub(1),
            Some(i) => Some(i + 1),
            None if reverse => jobs.len().checked_sub(1),
            None => Some(0),
        };
        if let Some(job) = next.and_then(|i| jobs.get(i)) {
            self.activate(job, win, cx);
        } else {
            self.hide(win, cx);
        }
    }

    /// Keep a one-click way back to background tasks. The current task
    /// stays in the visible range even with more jobs than the window fits.
    pub fn tab_strip(&self, win: &Window, cx: &App) -> Option<AnyElement> {
        let selected = self.1.as_ref()?.selected.get();
        // Reports already appear in the ordinary strip. Keep them reachable
        // here only while a full-screen search has hidden the workspace.
        let all = self.0.borrow();
        let jobs: Vec<_> = all
            .iter()
            .filter(|job| selected.is_some() || !matches!(job, Job::Space(_)))
            .cloned()
            .collect();
        if jobs.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let home = self.clone();
        let caption = label("job_workspace");
        let width = win.viewport_size().width / win.rem_size();
        let count = ((width - 13.) / 13.).floor().max(1.) as usize;
        let index = jobs
            .iter()
            .position(|j| Some(j.id()) == selected)
            .unwrap_or(jobs.len() - 1);
        let first = (index + 1).saturating_sub(count);
        let mut strip = div()
            .id("activity-strip")
            .test_support()
            .flex()
            .items_center()
            .min_w_0()
            .flex_shrink_0()
            .gap_1()
            .px_2()
            .pt_1()
            .bg(theme.sidebar)
            .border_b_1()
            .border_color(theme.border)
            .child(
                Button::new("activity-workspace")
                    .ghost()
                    .small()
                    .icon(assets::IconName::Folder)
                    .selected(selected.is_none())
                    .when(width >= 30., |b| b.label(caption.clone()))
                    .tooltip(caption)
                    .on_click(move |_, win, cx| home.hide(win, cx)),
            );
        for (ix, job) in jobs.iter().enumerate().skip(first).take(count) {
            let active = Some(job.id()) == selected;
            let (state, name) = job.state(cx);
            let tip = format!(
                "{} · {} · {}",
                label(job.kind().title()),
                label(state.key()),
                name
            );
            let icon = match job {
                Job::Space(_) => assets::IconName::ChartPie,
                Job::Search(_) => assets::IconName::Search,
            };
            let tabs = self.clone();
            let open = job.clone();
            strip = strip.child(
                div()
                    .id(("activity-tab", ix))
                    .test_support()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .px_2()
                    .h_8()
                    .min_w_0()
                    .flex_1()
                    .max_w(win.rem_size() * 21.)
                    .rounded_t_md()
                    .text_sm()
                    .cursor_pointer()
                    .bg(if active {
                        theme.background
                    } else {
                        theme.group_box
                    })
                    .border_t_2()
                    .border_color(if active { theme.primary } else { theme.border })
                    .hover(|d| d.bg(theme.secondary))
                    .tooltip(move |win, cx| Tooltip::new(tip.clone()).build(win, cx))
                    .on_click(move |_, win, cx| tabs.activate(&open, win, cx))
                    .child(Icon::new(icon).size_4())
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(name),
                    ),
            );
        }
        if jobs.len() > count {
            let all = self.clone();
            strip = strip.child(
                Button::new("activity-more")
                    .small()
                    .ghost()
                    .icon(assets::IconName::ChevronDown)
                    .tooltip(label("job_list"))
                    .dropdown_menu(move |menu, _, cx| {
                        let menu = all.entries(menu, ActivityKind::Search, selected, cx);
                        all.entries(menu, ActivityKind::Space, selected, cx)
                    }),
            );
        }
        Some(strip.into_any_element())
    }

    pub fn page(&self, win: &Window, cx: &App) -> Option<Div> {
        let id = self.selected()?;
        let job = self.0.borrow().iter().find(|job| job.id() == id)?.clone();
        let full = job.expanded(cx);
        let kind = job.kind();
        let title = label(kind.title());
        let list = self.clone();
        let hide = self.clone();
        let close = self.clone();
        let resize = job.clone();
        let keys = self.clone();
        let heading = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_2()
            .h_10()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("job-hide")
                    .ghost()
                    .small()
                    .icon(assets::IconName::ArrowLeft)
                    .tooltip(label("job_hide"))
                    .accessibility_label(label("job_hide"))
                    .on_click(move |_, win, cx| hide.dismiss(id, false, win, cx)),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                Button::new("job-list")
                    .ghost()
                    .small()
                    .icon(assets::IconName::ChevronDown)
                    .tooltip(label("job_list"))
                    .dropdown_menu(move |menu, _, cx| list.entries(menu, kind, Some(id), cx)),
            )
            .child(div().flex_1())
            .child(
                Button::new("job-expand")
                    .ghost()
                    .small()
                    .icon(if full {
                        IconName::WindowRestore
                    } else {
                        IconName::WindowMaximize
                    })
                    .tooltip(label(if full { "job_restore" } else { "job_expand" }))
                    .on_click(move |_, win, cx| resize.resize(win, cx)),
            )
            .child(
                Button::new("job-close")
                    .ghost()
                    .small()
                    .icon(IconName::Close)
                    .tooltip(label("job_close"))
                    .accessibility_label(label("job_close"))
                    .on_click(move |_, win, cx| close.dismiss(id, true, win, cx)),
            );
        let content = match job {
            Job::Space(s) => s.into_any_element(),
            Job::Search(s) => s.into_any_element(),
        };
        Some(
            div()
                .flex()
                .flex_col()
                .size_full()
                .bg(cx.theme().background)
                .text_color(cx.theme().foreground)
                .capture_key_down(move |event, win, cx| {
                    if win.has_active_dialog(cx) {
                        return;
                    }
                    let key = &event.keystroke;
                    let mods = key.modifiers;
                    let primary = mods.control || (mods.platform && cx.platform_info().is_mac());
                    match key.key.as_str() {
                        "escape" if mods == Modifiers::default() => {
                            let blank = keys.0.borrow().iter().find(|j| j.id() == id).is_some_and(
                                |job| matches!(job, Job::Search(s) if s.read(cx).blank(cx)),
                            );
                            keys.dismiss(id, blank, win, cx);
                        }
                        "w" if primary && !mods.shift && !mods.alt => {
                            keys.dismiss(id, true, win, cx)
                        }
                        "tab" if mods.control && !mods.platform && !mods.alt => {
                            keys.next(mods.shift, win, cx)
                        }
                        _ => return,
                    }
                    win.prevent_default();
                    cx.stop_propagation();
                })
                .when(!full, |d| d.children(self.tab_strip(win, cx)))
                .child(heading)
                .child(
                    div()
                        .id("activity-body")
                        .p_3()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .overflow_y_scroll()
                        .child(div().size_full().min_h(px(375.)).child(content)),
                ),
        )
    }
}
