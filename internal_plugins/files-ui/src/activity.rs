//! Jobs belong to one window. The desktop workspace gives each job a tab.
//! A standalone file pane supplies its own search tab switcher.
//! Returning to a job never starts another walk.
use super::*;
use crate::{search::Search, usage::SpaceAnalysis};
use gpui_kit::component::{WindowExt, menu::PopupMenu, tooltip::Tooltip};
use itinavis_ui_components::DropdownMenu;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

mod tabs;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    Search,
    Space,
    Rename,
}

impl ActivityKind {
    pub(crate) fn enabled(self) -> bool {
        use itinavis_plugins::Plugin;
        itinavis_plugins::enabled(match self {
            Self::Search => Plugin::Search,
            Self::Space => Plugin::Analysis,
            Self::Rename => Plugin::Files,
        })
    }

    fn title(self) -> &'static str {
        match self {
            Self::Search => "search.files",
            Self::Space => "usage.map.title",
            Self::Rename => "batch.title",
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
            Self::Draft => "activity.draft",
            Self::Running => "activity.running",
            Self::Stopped => "activity.stopped",
            Self::Done => "activity.done",
            Self::Failed => "activity.failed",
        }
    }
}

#[derive(Clone, Default)]
pub struct Activities {
    jobs: Rc<RefCell<Vec<Job>>>,
    workspace: bool,
    embedded: Rc<Cell<Option<EntityId>>>,
}

#[derive(Clone)]
pub(super) enum Job {
    Search(Entity<Search>),
    Space(Entity<SpaceAnalysis>),
    Rename(Entity<batch::Batch>),
}

impl Job {
    fn id(&self) -> EntityId {
        match self {
            Self::Search(s) => s.entity_id(),
            Self::Space(s) => s.entity_id(),
            Self::Rename(s) => s.entity_id(),
        }
    }
    fn kind(&self) -> ActivityKind {
        match self {
            Self::Search(_) => ActivityKind::Search,
            Self::Space(_) => ActivityKind::Space,
            Self::Rename(_) => ActivityKind::Rename,
        }
    }
    fn state(&self, cx: &App) -> (Status, String) {
        match self {
            Self::Search(s) => (s.read(cx).status(), s.read(cx).summary(cx)),
            Self::Space(s) => (s.read(cx).status(), s.read(cx).summary()),
            Self::Rename(s) => (s.read(cx).status(), s.read(cx).summary()),
        }
    }
    fn expanded(&self, cx: &App) -> bool {
        match self {
            Self::Search(s) => s.read(cx).expanded,
            Self::Space(s) => s.read(cx).expanded,
            Self::Rename(s) => s.read(cx).expanded,
        }
    }
    fn host(&self, cx: &App) -> Option<WeakEntity<FilePane>> {
        match self {
            Self::Search(s) => s.read(cx).host.clone(),
            Self::Space(s) => s.read(cx).host.clone(),
            Self::Rename(s) => s.read(cx).host.clone(),
        }
    }

    fn resize_shortcut(&self, event: &KeyDownEvent, win: &mut Window, cx: &mut App) {
        let key = &event.keystroke;
        let mods = key.modifiers;
        if key.key != "enter"
            || !mods.shift
            || mods.alt
            || !(mods.control && !mods.platform
                || mods.platform && !mods.control && cx.platform_info().is_mac())
        {
            return;
        }
        match self {
            Self::Rename(s) => s.update(cx, |s, cx| {
                s.expanded = !s.expanded;
                cx.notify();
            }),
            Self::Search(s) => s.update(cx, |s, cx| {
                s.expanded = !s.expanded;
                cx.notify();
            }),
            Self::Space(s) => s.update(cx, |s, cx| {
                s.expanded = !s.expanded;
                cx.notify();
            }),
        }
        if let Some(host) = self.host(cx) {
            let _ = host.update(cx, |_, cx| cx.emit(PaneEvent::ExpandActivity));
        }
        win.prevent_default();
        cx.stop_propagation();
        win.refresh();
    }
    fn show(&self, jobs: &Activities, win: &mut Window, cx: &mut App) {
        if jobs.in_tabs() {
            if let Some(host) = self.host(cx) {
                let _ = host.update(cx, |_, cx| cx.emit(PaneEvent::Reveal));
            }
            return;
        }
        let Self::Space(space) = self else {
            jobs.select_embedded(self, win, cx);
            return;
        };
        let space = space.clone();
        let view = space.clone();
        let job = self.clone();
        let jobs = jobs.clone();
        win.open_dialog(cx, move |dialog, win, cx| {
            let full = job.expanded(cx);
            let title = label(job.kind().title());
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
                        .accessibility_label(label("activity.list"))
                        .tooltip(label("activity.list"))
                        .dropdown_menu(move |menu, _, cx| list.entries(menu, kind, Some(id), cx)),
                )
                .child(
                    Button::new("job-hide")
                        .ghost()
                        .small()
                        .icon(assets::IconName::Minus)
                        .accessibility_label(label("activity.hide"))
                        .tooltip(label("activity.hide"))
                        .on_click(|_, win, cx| win.close_dialog(cx)),
                )
                .child(
                    Button::new("job-close")
                        .ghost()
                        .small()
                        .icon(IconName::Close)
                        .accessibility_label(label("activity.close"))
                        .tooltip(label("activity.close"))
                        .on_click(move |_, win, cx| {
                            close.jobs.borrow_mut().retain(|j| j.id() != id);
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
                        jobs.jobs
                            .borrow_mut()
                            .retain(|j| j.id() != id || j.state(cx).0 != Status::Draft);
                        true
                    }
                });
            dialog.child(
                div()
                    .capture_key_down(move |event, win, cx| resize.resize_shortcut(event, win, cx))
                    .child(view.clone()),
            )
        });
        win.defer(cx, move |win, cx| space.focus_handle(cx).focus(win, cx));
    }
}

impl Activities {
    pub fn has(&self, kind: ActivityKind) -> bool {
        self.jobs.borrow().iter().any(|j| j.kind() == kind)
    }

    fn add(&self, job: Job, win: &mut Window, cx: &mut App) {
        self.jobs.borrow_mut().push(job.clone());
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
        let jobs = self.jobs.borrow();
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
                        "activity.in_progress"
                    } else {
                        "activity.saved"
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
                            let next = list
                                .jobs
                                .borrow()
                                .iter()
                                .find(|job| job.id() == id)
                                .cloned();
                            if let Some(job) = next {
                                if current.is_some()
                                    && !list.in_tabs()
                                    && kind == ActivityKind::Space
                                {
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
                    ("activity.current", true) => "usage.analysis.current_tab",
                    ("activity.selected", true) => "usage.analysis.selected_tab",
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
                                ActivityKind::Rename => p.batch_rename(win, cx),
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
                ActivityKind::Search => menu = menu.item(start("activity.new_search", false)),
                ActivityKind::Rename => menu = menu.item(start("batch.title", false)),
                ActivityKind::Space => {
                    menu = menu.item(start("activity.current", false));
                    if selected {
                        menu = menu.item(start("activity.selected", true));
                    }
                }
            }
            self.entries(menu, kind, None, cx)
        })
    }
}

impl FilePane {
    pub fn is_activity(&self) -> bool {
        self.activity.is_some()
    }

    pub fn is_search(&self) -> bool {
        matches!(&self.activity, Some(Job::Search(_)))
    }

    pub fn renaming(&self, cx: &App) -> bool {
        self.rename.as_ref().is_some_and(|edit| edit.busy)
            || matches!(&self.activity, Some(Job::Rename(view)) if view.read(cx).busy)
    }

    pub fn is_analysis(&self) -> bool {
        matches!(&self.activity, Some(Job::Space(_)))
    }

    pub fn activity_origin(&self, cx: &App) -> Option<EntityId> {
        Some(match self.activity.as_ref()? {
            Job::Space(view) => view.read(cx).pane.entity_id(),
            Job::Rename(view) => view.read(cx).pane.entity_id(),
            Job::Search(view) => view.read(cx).pane.entity_id(),
        })
    }

    pub fn activity_caption(&self, cx: &App) -> Option<String> {
        Some(match self.activity.as_ref()? {
            Job::Space(view) => view.read(cx).caption(),
            Job::Rename(_) => label("batch.title"),
            Job::Search(view) => {
                format!("{} · {}", label("search.files"), view.read(cx).summary(cx))
            }
        })
    }

    pub fn focus_activity(&self, win: &mut Window, cx: &mut App) {
        match &self.activity {
            Some(Job::Space(s)) => s.focus_handle(cx).focus(win, cx),
            Some(Job::Rename(s)) => s.update(cx, |s, cx| s.focus(win, cx)),
            Some(Job::Search(s)) => s.update(cx, |s, cx| s.focus(win, cx)),
            None => {}
        }
    }

    pub fn activity_expanded(&self, cx: &App) -> bool {
        self.activity.as_ref().is_some_and(|job| job.expanded(cx))
    }

    pub fn activity_summary(&self, cx: &App) -> Option<String> {
        let job = self.activity.as_ref()?;
        Some(match job {
            Job::Space(view) => view.read(cx).summary(),
            Job::Rename(view) => view.read(cx).summary(),
            Job::Search(view) => label(view.read(cx).status().key()),
        })
    }

    pub(crate) fn open_search_tab(
        &self,
        search: Entity<Search>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.activities.in_tabs() {
            self.activities.add(Job::Search(search), win, cx);
            return;
        }
        self.open_activity(self.activity_location(), Job::Search(search), cx);
    }

    fn activity_location(&self) -> Location {
        let mut folder = self.folder.clone();
        if folder.source.is_remote() {
            folder.source = Arc::new(tabs::SearchFolder {
                elevated: folder.source.is_elevated(),
            });
        }
        folder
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
        let location = if selected {
            self.folder.at(self.current().unwrap().path.clone())
        } else {
            self.folder.clone()
        };
        self.open_activity(location, Job::Space(view), cx);
    }

    pub fn can_batch_rename(&self) -> bool {
        self.activities.in_tabs()
            && !self.current_folder_marked()
            && !self.search_offline
            && self.can_move()
            && (!self.branch_view()
                || self
                    .selected_items()
                    .iter()
                    .all(|e| e.path.parent() == Some(&self.folder.path)))
            && self.folder.source.publication() == itinavis_files::Publication::Staged
    }

    pub fn batch_rename(&self, win: &mut Window, cx: &mut Context<Self>) {
        if self.can_batch_rename() {
            let origin = cx.entity();
            let folder = self.activity_location();
            let view = cx.new(|cx| batch::Batch::new(self, &origin, folder.clone(), win, cx));
            self.open_activity(folder, Job::Rename(view), cx);
        }
    }

    // Each activity gets a normal, independently movable tab. The host
    // renders the original job, so opening it never lists the directory twice.
    fn open_activity(&self, location: Location, job: Job, cx: &mut Context<Self>) {
        let host = cx.new(|cx| {
            let mut host = Self::new_inner(location, self.options, Some(job.clone()), cx);
            host.activities = self.activities.clone();
            let id = job.id();
            cx.on_release(move |pane, _| {
                pane.activities.jobs.borrow_mut().retain(|j| j.id() != id);
            })
            .detach();
            host
        });
        match &job {
            Job::Search(view) => view.update(cx, |view, _| view.host = Some(host.downgrade())),
            Job::Space(view) => view.update(cx, |view, _| view.host = Some(host.downgrade())),
            Job::Rename(view) => view.update(cx, |view, _| view.host = Some(host.downgrade())),
        }
        self.activities.jobs.borrow_mut().push(job);
        cx.emit(PaneEvent::OpenActivity(host));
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
