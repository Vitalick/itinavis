//! Jobs belong to one window. The desktop workspace gives each job a tab.
//! An embedded file pane without a workspace can present the same job in a dialog.
//! Returning to a job never starts another walk.
use super::*;
use crate::{search::Search, usage::SpaceAnalysis};
use gpui_kit::component::{
    WindowExt,
    menu::{DropdownMenu, PopupMenu},
    tooltip::Tooltip,
};
use std::{cell::RefCell, rc::Rc};

mod tabs;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    Search,
    Space,
}

impl ActivityKind {
    pub(crate) fn enabled(self) -> bool {
        use itinavis_plugins::Plugin;
        itinavis_plugins::enabled(match self {
            Self::Search => Plugin::Search,
            Self::Space => Plugin::Analysis,
        })
    }

    fn title(self) -> &'static str {
        match self {
            Self::Search => "search_files",
            Self::Space => "size_map",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Status {
    Draft,
    Running,
    Stopped,
    Done,
    Failed,
}

impl Status {
    fn key(self) -> &'static str {
        match self {
            Self::Draft => "job_draft",
            Self::Running => "job_running",
            Self::Stopped => "job_stopped",
            Self::Done => "job_done",
            Self::Failed => "job_failed",
        }
    }
}

#[derive(Clone, Default)]
pub struct Activities(Rc<RefCell<Vec<Job>>>, Option<Rc<tabs::Deck>>);

#[derive(Clone)]
enum Job {
    Search(Entity<Search>),
    Space(Entity<SpaceAnalysis>),
}

impl Job {
    fn id(&self) -> EntityId {
        match self {
            Self::Search(s) => s.entity_id(),
            Self::Space(s) => s.entity_id(),
        }
    }
    fn kind(&self) -> ActivityKind {
        match self {
            Self::Search(_) => ActivityKind::Search,
            Self::Space(_) => ActivityKind::Space,
        }
    }
    fn state(&self, cx: &App) -> (Status, String) {
        match self {
            Self::Search(s) => (s.read(cx).status(), s.read(cx).summary(cx)),
            Self::Space(s) => (s.read(cx).status(), s.read(cx).summary()),
        }
    }
    fn expanded(&self, cx: &App) -> bool {
        match self {
            Self::Search(s) => s.read(cx).expanded,
            Self::Space(s) => s.read(cx).expanded,
        }
    }
    fn resize(&self, win: &mut Window, cx: &mut App) {
        match self {
            Self::Search(s) => s.update(cx, |s, cx| {
                s.expanded = !s.expanded;
                cx.notify();
            }),
            Self::Space(s) => s.update(cx, |s, cx| {
                s.expanded = !s.expanded;
                cx.notify();
            }),
        }
        win.refresh();
    }
    fn show(&self, jobs: &Activities, win: &mut Window, cx: &mut App) {
        if jobs.in_tabs() {
            jobs.activate(self, win, cx);
            return;
        }
        let job = self.clone();
        let jobs = jobs.clone();
        win.open_dialog(cx, move |dialog, win, cx| {
            let full = job.expanded(cx);
            let title = label(job.kind().title());
            let toggle = label(if full { "job_restore" } else { "job_expand" });
            let id = job.id();
            let resize = job.clone();
            let close = jobs.clone();
            let list = jobs.clone();
            let kind = job.kind();
            let heading = div()
                .flex()
                .gap_1()
                .items_center()
                .w_full()
                .child(div().flex_1().min_w_0().truncate().child(title.clone()))
                .child(
                    Button::new("job-list")
                        .ghost()
                        .small()
                        .icon(assets::IconName::ChevronDown)
                        .accessibility_label(label("job_list"))
                        .tooltip(label("job_list"))
                        .dropdown_menu(move |menu, _, cx| list.entries(menu, kind, Some(id), cx)),
                )
                .child(
                    Button::new("job-hide")
                        .ghost()
                        .small()
                        .icon(assets::IconName::Minus)
                        .accessibility_label(label("job_hide"))
                        .tooltip(label("job_hide"))
                        .on_click(|_, win, cx| win.close_dialog(cx)),
                )
                .child(
                    Button::new("job-expand")
                        .ghost()
                        .small()
                        .icon(if full {
                            IconName::WindowRestore
                        } else {
                            IconName::WindowMaximize
                        })
                        .accessibility_label(toggle.clone())
                        .tooltip(toggle)
                        .on_click(move |_, win, cx| resize.resize(win, cx)),
                )
                .child(
                    Button::new("job-close")
                        .ghost()
                        .small()
                        .icon(IconName::Close)
                        .accessibility_label(label("job_close"))
                        .tooltip(label("job_close"))
                        .on_click(move |_, win, cx| {
                            close.0.borrow_mut().retain(|j| j.id() != id);
                            win.close_dialog(cx);
                        }),
                );
            let size = win.viewport_size();
            let width = if full {
                size.width
            } else {
                (size.width - px(36.)).min(px(960.))
            };
            let dialog = dialog
                .close_button(false)
                .title(heading)
                .width(width)
                .when(full, |d| d.margin_top(px(8.)))
                .on_cancel({
                    let jobs = jobs.clone();
                    move |_, _, cx| {
                        // Escape hides live work. Do not accumulate untouched blank forms.
                        jobs.0
                            .borrow_mut()
                            .retain(|j| j.id() != id || j.state(cx).0 != Status::Draft);
                        true
                    }
                });
            match &job {
                Self::Search(s) => {
                    let query = s.clone();
                    dialog
                        .on_ok(move |_, win, cx| {
                            query.update(cx, |s, cx| s.confirm(win, cx));
                            false
                        })
                        .child(s.clone())
                }
                Self::Space(s) => dialog.child(s.clone()),
            }
        });
        let job = self.clone();
        win.defer(cx, move |win, cx| match job {
            Self::Search(s) => s.update(cx, |s, cx| s.focus(win, cx)),
            Self::Space(s) => s.focus_handle(cx).focus(win, cx),
        });
    }
}

impl Activities {
    pub fn has(&self, kind: ActivityKind) -> bool {
        self.0.borrow().iter().any(|j| j.kind() == kind)
    }

    pub(crate) fn add_search(&self, search: Entity<Search>, win: &mut Window, cx: &mut App) {
        self.add(Job::Search(search), win, cx);
    }

    fn add(&self, job: Job, win: &mut Window, cx: &mut App) {
        self.0.borrow_mut().push(job.clone());
        job.show(self, win, cx);
    }

    /// The same picker is used in the main menu, the folder toolbar and an open dialog.
    fn entries(
        &self,
        mut menu: PopupMenu,
        kind: ActivityKind,
        current: Option<EntityId>,
        cx: &App,
    ) -> PopupMenu {
        let jobs = self.0.borrow();
        let items: Vec<_> = jobs
            .iter()
            .rev()
            .filter(|j| j.kind() == kind)
            .map(|job| (job, job.state(cx)))
            .collect();
        for running in [true, false] {
            let mut first = true;
            for (ix, (job, (state, name))) in items.iter().enumerate() {
                if (*state == Status::Running) != running {
                    continue;
                }
                if first {
                    if current.is_none()
                        || !running && items.iter().any(|(_, (s, _))| *s == Status::Running)
                    {
                        menu = menu.separator();
                    }
                    menu = menu.label(label(if running {
                        "job_in_progress"
                    } else {
                        "job_saved"
                    }));
                    first = false;
                }
                let text = format!("{} · {name}", label(state.key()));
                let id = job.id();
                let list = self.clone();
                menu = menu.item(
                    PopupMenuItem::element({
                        let text = text.clone();
                        move |win, _| {
                            let tip = text.clone();
                            // Intrinsic path width must not extend the row's hit area
                            // beyond the popup, including in an expanded window.
                            let width =
                                (win.viewport_size().width - px(80.)).min(win.rem_size() * 21.);
                            div()
                                .id(("job-item", ix))
                                .test_support()
                                .flex_1()
                                .min_w_0()
                                .max_w(width)
                                .truncate()
                                .text_ellipsis_middle()
                                .child(text.clone())
                                .tooltip(move |win, cx| Tooltip::new(tip.clone()).build(win, cx))
                        }
                    })
                    .accessibility_label(text)
                    .checked(current == Some(id))
                    .on_click(move |_, win, cx| {
                        if current == Some(id) {
                            return;
                        }
                        let list = list.clone();
                        win.defer(cx, move |win, cx| {
                            let next = list.0.borrow().iter().find(|job| job.id() == id).cloned();
                            if let Some(job) = next {
                                if current.is_some() && !list.in_tabs() {
                                    win.close_dialog(cx);
                                }
                                job.show(&list, win, cx);
                            }
                        });
                    }),
                );
            }
        }
        menu.scrollable(true)
    }

    pub fn choices(
        &self,
        kind: ActivityKind,
        source: Option<(WeakEntity<FilePane>, bool)>,
        focus: Option<FocusHandle>,
        win: &mut Window,
        cx: &mut App,
    ) -> Entity<PopupMenu> {
        PopupMenu::build(win, cx, |menu, win, cx| {
            let ready = source.is_some() && kind.enabled();
            let selected = source.as_ref().is_some_and(|(_, selected)| *selected);
            let pane = source.map(|(pane, _)| pane);
            let mut menu = menu
                .accessibility_label(label(kind.title()))
                .when_some(focus, |m, f| m.action_context(f))
                .min_w((win.rem_size() * 17.).min(win.viewport_size().width - px(16.)))
                .max_w((win.rem_size() * 32.).min(win.viewport_size().width - px(16.)))
                .max_h(win.viewport_size().height * 0.78);
            let start = |key: &'static str, child: bool| {
                let pane = pane.clone();
                let caption = match (key, self.in_tabs()) {
                    ("job_current", true) => "space_current_tab",
                    ("job_selected", true) => "space_selected_tab",
                    _ => key,
                };
                PopupMenuItem::element(move |_, _| {
                    div().id(key).test_support().flex_1().child(label(caption))
                })
                .accessibility_label(label(caption))
                .disabled(!ready)
                .on_click(move |_, win, cx| {
                    let Some(pane) = pane.clone() else { return };
                    win.defer(cx, move |win, cx| {
                        let _ = pane.update(cx, |p, cx| {
                            if !p.ready() {
                                return;
                            }
                            match kind {
                                ActivityKind::Search => p.search_files(win, cx),
                                ActivityKind::Space => {
                                    if child && !p.on_folder() {
                                        return;
                                    }
                                    p.open_analysis(child, win, cx);
                                }
                            }
                        });
                    });
                })
            };
            match kind {
                ActivityKind::Search => menu = menu.item(start("job_new_search", false)),
                ActivityKind::Space => {
                    menu = menu.item(start("job_current", false));
                    if selected {
                        menu = menu.item(start("job_selected", true));
                    }
                }
            }
            self.entries(menu, kind, None, cx)
        })
    }
}

impl FilePane {
    pub fn is_analysis(&self) -> bool {
        self.analysis.is_some()
    }

    pub fn analysis_caption(&self, cx: &App) -> Option<String> {
        self.analysis.as_ref().map(|view| view.read(cx).caption())
    }

    pub fn analysis_focus(&self, cx: &App) -> Option<FocusHandle> {
        self.analysis.as_ref().map(|view| view.focus_handle(cx))
    }

    pub fn analysis_expanded(&self, cx: &App) -> bool {
        self.analysis
            .as_ref()
            .is_some_and(|view| view.read(cx).expanded)
    }

    pub fn analysis_summary(&self, cx: &App) -> Option<String> {
        self.analysis.as_ref().map(|view| view.read(cx).summary())
    }

    pub(crate) fn open_analysis(&self, selected: bool, win: &mut Window, cx: &mut Context<Self>) {
        if !ActivityKind::Space.enabled() || !self.ready() || (selected && !self.on_folder()) {
            return;
        }
        let owner = cx.weak_entity();
        let view = cx.new(|cx| SpaceAnalysis::new(self, owner, selected, cx));
        if !self.activities.in_tabs() {
            self.activities.add(Job::Space(view), win, cx);
            return;
        }
        // A report has a real pane in the source group. Its visual content
        // is the report itself, so no additional folder listing is issued.
        let location = if selected {
            self.folder.at(self.current().unwrap().path.clone())
        } else {
            self.folder.clone()
        };
        let host = cx.new(|cx| {
            let mut host = Self::new_inner(location, self.options, Some(view.clone()), cx);
            host.activities = self.activities.clone();
            let id = view.entity_id();
            cx.on_release(move |pane, _| {
                pane.activities.0.borrow_mut().retain(|j| j.id() != id);
            })
            .detach();
            host
        });
        view.update(cx, |view, _| view.host = Some(host.downgrade()));
        self.activities.0.borrow_mut().push(Job::Space(view));
        cx.emit(PaneEvent::OpenAnalysis(host));
    }

    pub fn set_activities(&mut self, jobs: Activities) {
        self.activities = jobs;
    }

    pub fn analysis_menu(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !ActivityKind::Space.enabled() {
            return;
        }
        let source = self.ready().then(|| (cx.weak_entity(), self.on_folder()));
        let menu = self
            .activities
            .choices(ActivityKind::Space, source, win.focused(cx), win, cx);
        self.show_header_menu(drives::HeaderMenu::Space, menu, win, cx);
    }
}
