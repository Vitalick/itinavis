//! A search is owned by its tab, not by the file tab that started it.
//! The latter is only the navigation target for search hits.
use super::*;

// A search tab needs its path and privilege marker for window chrome.
// Never keep the authenticated provider alive just to draw the tab.
pub(super) struct SearchFolder {
    pub(super) elevated: bool,
}

impl itinavis_files::FileSource for SearchFolder {
    fn is_remote(&self) -> bool {
        true
    }

    fn is_elevated(&self) -> bool {
        self.elevated
    }

    fn list(&self, _: &Path) -> std::io::Result<Vec<Entry>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn open(&self, _: &Path) -> std::io::Result<Box<dyn std::io::Read + Send>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

impl Activities {
    pub fn tabbed() -> Self {
        Self {
            workspace: true,
            ..Default::default()
        }
    }

    pub(crate) fn in_tabs(&self) -> bool {
        self.workspace
    }

    /// Transfer the job with its visible tab. Moving the original folder by
    /// itself must not also move any of the user's other tabs.
    pub fn adopt_pane(&self, pane: &Entity<FilePane>, win: &mut Window, cx: &mut App) {
        let previous = pane.read(cx).activities.clone();
        if Rc::ptr_eq(&previous.jobs, &self.jobs) {
            return;
        }
        if let Some(job) = pane.read(cx).activity.clone() {
            previous.jobs.borrow_mut().retain(|j| j.id() != job.id());
            match &job {
                Job::Search(s) => s.update(cx, |s, cx| s.rebind(win, cx)),
                Job::Space(s) => s.update(cx, SpaceAnalysis::cancel_reveal),
                Job::Rename(s) => s.update(cx, |s, cx| s.rebind(win, cx)),
            }
            self.jobs.borrow_mut().push(job);
        }
        pane.update(cx, |p, _| p.set_activities(self.clone()));
    }

    // Standalone panes have no outer workspace. Keep their searches local
    // to the pane, with a way back to files and to every background task.
    pub(super) fn select_embedded(&self, job: &Job, win: &mut Window, cx: &mut App) {
        let Job::Search(search) = job else { return };
        let search = search.clone();
        self.embedded.set(Some(job.id()));
        win.refresh();
        let selected = self.embedded.clone();
        win.defer(cx, move |win, cx| {
            if selected.get() == Some(search.entity_id()) {
                search.update(cx, |s, cx| s.focus(win, cx));
            }
        });
    }

    pub(crate) fn showing(&self, id: EntityId) -> bool {
        self.embedded.get().is_none_or(|current| current == id)
    }

    pub(crate) fn reveal_origin(&self, win: &mut Window, cx: &mut App) {
        if self.workspace {
            // The source's PaneEvent::Reveal activates its own window and tab.
            return;
        }
        if self.embedded.take().is_some() {
            win.refresh();
        } else {
            // Only a standalone analysis can still be displayed in a dialog.
            win.close_dialog(cx);
        }
    }

    fn dismiss_search(&self, search: &Entity<Search>, close: bool, win: &mut Window, cx: &mut App) {
        if self.workspace {
            let view = search.read(cx);
            let target = if close {
                view.host.clone()
            } else {
                Some(view.pane.clone())
            };
            if let Some(target) = target {
                let event = if close {
                    PaneEvent::CloseActivity
                } else {
                    PaneEvent::Reveal
                };
                let _ = target.update(cx, |_, cx| cx.emit(event));
            }
        } else {
            if close {
                self.jobs
                    .borrow_mut()
                    .retain(|j| j.id() != search.entity_id());
            }
            self.reveal_origin(win, cx);
        }
    }

    pub(crate) fn embedded_picker(&self) -> Option<impl IntoElement + use<>> {
        if self.workspace || !self.has(ActivityKind::Search) {
            return None;
        }
        let jobs = self.clone();
        Some(
            Button::new("embedded-searches")
                .ghost()
                .small()
                .icon(assets::IconName::Search)
                .label(label("search.files"))
                .dropdown_menu(move |menu, _, cx| {
                    jobs.entries(menu, ActivityKind::Search, None, cx)
                }),
        )
    }
}

impl FilePane {
    pub(crate) fn activity_body(&self, cx: &Context<Self>) -> Option<Div> {
        let job = self.activity.clone().or_else(|| {
            let current = self.activities.embedded.get()?;
            self.activities
                .jobs
                .borrow()
                .iter()
                .find(|job| job.id() == current)
                .cloned()
        })?;
        let body = div().size_full().p_2().min_h_0().min_w_0();
        let search = match &job {
            Job::Space(view) => return Some(body.child(view.clone())),
            Job::Rename(view) => return Some(body.child(view.clone())),
            Job::Search(search) => search.clone(),
        };
        let id = job.id();
        let full = job.expanded(cx);
        let toggle = label(if full {
            "activity.restore"
        } else {
            "activity.expand"
        });
        let origin = search.read(cx).pane.upgrade().is_some();
        let list = self.activities.clone();
        let hide = list.clone();
        let back = search.clone();
        let keys = list.clone();
        let input = search.clone();
        let close = list.clone();
        let target = search.clone();
        let title = div()
            .flex()
            .gap_1()
            .items_center()
            .flex_shrink_0()
            .child(
                Button::new("job-hide")
                    .small()
                    .ghost()
                    .icon(assets::IconName::ArrowLeft)
                    .accessibility_label(label("usage.analysis.origin"))
                    .tooltip(label("usage.analysis.origin"))
                    .disabled(!origin)
                    .on_click(move |_, win, cx| hide.dismiss_search(&back, false, win, cx)),
            )
            .child(
                Button::new("job-list")
                    .small()
                    .ghost()
                    .label(label("search.files"))
                    .icon(assets::IconName::ChevronDown)
                    .tooltip(label("activity.list"))
                    .dropdown_menu(move |menu, _, cx| {
                        list.entries(menu, ActivityKind::Search, Some(id), cx)
                    }),
            )
            .child(div().flex_1())
            .child(
                Button::new("job-expand")
                    .small()
                    .ghost()
                    .icon(if full {
                        IconName::WindowRestore
                    } else {
                        IconName::WindowMaximize
                    })
                    .accessibility_label(toggle.clone())
                    .tooltip(toggle)
                    .on_click(move |_, win, cx| {
                        job.resize(win, cx);
                        if let Job::Search(view) = &job
                            && let Some(host) = view.read(cx).host.clone()
                        {
                            let _ = host.update(cx, |_, cx| cx.emit(PaneEvent::ExpandActivity));
                        }
                    }),
            )
            .child(
                Button::new("job-close")
                    .small()
                    .ghost()
                    .icon(IconName::Close)
                    .accessibility_label(label("activity.close"))
                    .tooltip(label("activity.close"))
                    .on_click(move |_, win, cx| close.dismiss_search(&target, true, win, cx)),
            );
        Some(
            body.flex()
                .flex_col()
                .gap_1()
                .capture_key_down(move |event, win, cx| {
                    if win.has_active_dialog(cx) {
                        return;
                    }
                    let key = &event.keystroke;
                    let mods = key.modifiers;
                    let primary = mods.control || (mods.platform && cx.platform_info().is_mac());
                    let close = match key.key.as_str() {
                        "escape" if mods == Modifiers::default() => {
                            let view = input.read(cx);
                            view.blank(cx) || view.pane.upgrade().is_none()
                        }
                        "w" if primary && !mods.shift && !mods.alt => true,
                        _ => return,
                    };
                    keys.dismiss_search(&input, close, win, cx);
                    win.prevent_default();
                    cx.stop_propagation();
                })
                .child(title)
                .child(
                    div()
                        .id("search-tab")
                        .test_support()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .overflow_y_scroll()
                        .child(div().size_full().min_h(px(375.)).child(search)),
                ),
        )
    }
}
