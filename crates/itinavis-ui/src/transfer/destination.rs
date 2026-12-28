//! Pick among visible writable panes before opening the usual transfer form.
use super::*;
use crate::tabs::TabId;

pub(super) struct Pending {
    pub action: TaskAction,
    pub source: Location,
    pub source_name: String,
    pub items: Vec<Entry>,
}

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub tab: TabId,
    x: f32,
    y: f32,
}

impl Target {
    fn arrow(self) -> &'static str {
        if self.x.abs() >= self.y.abs() {
            if self.x > 0. { "→" } else { "←" }
        } else if self.y > 0. {
            "↓"
        } else {
            "↑"
        }
    }

    fn distance(self) -> f32 {
        self.x * self.x + self.y * self.y
    }
}

// Use the actual pane centers after layout. Before the first paint, split
// the parent evenly so keyboard commands still have a consistent default.
fn centers(node: &Layout, rect: [f32; 4], out: &mut Vec<(PaneId, f32, f32)>) {
    let [x, y, w, h] = rect;
    match node {
        Layout::Pane(id) => out.push((*id, x + w / 2., y + h / 2.)),
        Layout::Split { axis, children } => {
            let (dx, dy) = match axis {
                SplitAxis::Columns => (w / 2., 0.),
                SplitAxis::Rows => (0., h / 2.),
            };
            centers(&children[0], [x, y, w - dx, h - dy], out);
            centers(&children[1], [x + dx, y + dy, w - dx, h - dy], out);
        }
    }
}

fn accepts_selection(source: &FilePane, target: &Location) -> bool {
    let folder = source.folder();
    if !folder.same_storage(target) {
        return true;
    }
    if source.current_folder_marked() && same_folder(&source.selection_source(), target) {
        return false;
    }
    if same_folder(folder, target) {
        return source.branch_view() && !source.selection_conflicts_with(&folder.path);
    }
    // Two mounts may present the same storage under different roots.
    let path = target.storage_path();
    let Ok(relative) = path.strip_prefix(folder.storage_path()) else {
        return true;
    };
    !source.selection_conflicts_with(&folder.path.join(relative))
}

impl Workspace {
    pub(super) fn transfer_targets(&self, cx: &App) -> Vec<Target> {
        self.matching_targets(cx, accepts_selection)
    }

    // Prefer a different destination. When a split shows the same local folder
    // twice, Copy can still create numbered siblings. Move must never do this.
    pub(crate) fn duplicate_target(&self, cx: &App) -> Option<TabId> {
        self.matching_targets(cx, |source, target| {
            !source.branch_view()
                && !source.current_folder_marked()
                && source.folder().source.local_staging()
                && target.source.local_staging()
                && same_folder(source.folder(), target)
        })
        .first()
        .map(|t| t.tab)
    }

    fn matching_targets(
        &self,
        cx: &App,
        accepts: impl Fn(&FilePane, &Location) -> bool,
    ) -> Vec<Target> {
        if self.solo || self.expanded || !self.files.contains_key(&self.active) {
            return vec![];
        }
        let current = self.group(self.active);
        let visible = |group| {
            if self.preview.as_ref().is_some_and(|p| p.covers(group)) {
                return None;
            }
            let tab = self.groups.get(&group)?.active;
            let slot = self.files.get(&tab)?;
            if slot.terminal_tab
                || slot.attempt.is_some()
                || slot.resume.is_some()
                || slot.session.as_ref().is_some_and(|s| s.disconnected())
            {
                return None;
            }
            let pane = slot.pane.read(cx);
            pane.ready().then_some((tab, pane))
        };
        let Some((_, source)) = visible(current) else {
            return vec![];
        };
        if !source.has_selection() {
            return vec![];
        }
        let mut panes = vec![];
        centers(&self.layout, [0., 0., 1., 1.], &mut panes);
        if panes
            .iter()
            .all(|(id, _, _)| self.window_areas.center(*id).is_some())
        {
            for (id, x, y) in &mut panes {
                if let Some((cx, cy)) = self.window_areas.center(*id) {
                    (*x, *y) = (cx, cy);
                }
            }
        }
        let Some(&(_, x0, y0)) = panes.iter().find(|p| p.0 == current) else {
            return vec![];
        };
        let mut targets: Vec<_> = panes
            .into_iter()
            .filter_map(|(id, x, y)| {
                if id == current {
                    return None;
                }
                let (tab, pane) = visible(id)?;
                (pane.writable() && accepts(source, pane.folder())).then_some(Target {
                    tab,
                    x: x - x0,
                    y: y - y0,
                })
            })
            .collect();
        targets.sort_by(|a, b| a.distance().total_cmp(&b.distance()));
        targets
    }

    pub(crate) fn transfer_direction(&self, cx: &App) -> Option<&'static str> {
        match self.transfer_targets(cx).as_slice() {
            [] => None,
            [only] => Some(only.arrow()),
            _ => Some("⇆"),
        }
    }

    pub(super) fn pick_destination(
        &mut self,
        targets: Vec<Target>,
        pending: Pending,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choices: Vec<_> = targets
            .into_iter()
            .map(|target| {
                let folder = self.files[&target.tab].pane.read(cx).folder().clone();
                let title = self.transfer_source_name(target.tab, &folder, cx);
                Choice {
                    target,
                    folder,
                    title,
                }
            })
            .collect();
        self.transfers.highlight = Some(choices[0].target.tab);
        let owner = cx.weak_entity();
        let focus = cx.focus_handle();
        let view = cx.new(|_| DestinationPicker {
            choices,
            owner: owner.clone(),
            source: self.active,
            pending: Some(pending),
            selected: 0,
            focus: focus.clone(),
            scroll: ScrollHandle::new(),
        });
        win.open_dialog(cx, move |dialog, win, _| {
            let owner = owner.clone();
            dialog
                .title(label("transfer.copy.choose_folder"))
                .centered()
                .width(win.rem_size() * 31.)
                .overlay(false)
                .keyboard(false)
                .child(view.clone())
                .on_close(move |_, _, cx| {
                    let _ = owner.update(cx, |w, cx| {
                        w.transfers.highlight = None;
                        cx.notify();
                    });
                })
        });
        focus.focus(win, cx);
        cx.notify();
    }
}

struct Choice {
    target: Target,
    folder: Location,
    title: String,
}

struct DestinationPicker {
    choices: Vec<Choice>,
    owner: WeakEntity<Workspace>,
    source: TabId,
    pending: Option<Pending>,
    selected: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl DestinationPicker {
    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index;
        self.scroll.scroll_to_item(index);
        let _ = self.owner.update(cx, |w, cx| {
            w.transfers.highlight = Some(self.choices[index].target.tab);
            cx.notify();
        });
        cx.notify();
    }

    fn finish(&mut self, choice: Option<usize>, win: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        let selected = choice.map(|index| &self.choices[index]);
        win.close_dialog(cx);
        let _ = self.owner.update(cx, |w, cx| {
            w.transfers.highlight = None;
            cx.notify();
            let Some(chosen) = selected else {
                return;
            };
            let tab = chosen.target.tab;
            // Do not redirect to another session if this target was closed,
            // switched, disconnected or navigated while the picker was open.
            if w.active != self.source || !w.transfer_targets(cx).iter().any(|t| t.tab == tab) {
                return;
            }
            let folder = w.files[&tab].pane.read(cx).folder();
            if folder.path != chosen.folder.path
                || !Arc::ptr_eq(&folder.source, &chosen.folder.source)
            {
                return;
            }
            w.transfer_entries_to(
                pending.action,
                pending.source,
                pending.source_name,
                pending.items,
                Some(TransferTarget::new(tab, None)),
                win,
                cx,
            );
        });
    }

    fn key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let count = self.choices.len();
        match key {
            "escape" => self.finish(None, win, cx),
            "enter" | "space" => self.finish(Some(self.selected), win, cx),
            "tab" => self.choose(
                (self.selected
                    + if event.keystroke.modifiers.shift {
                        count - 1
                    } else {
                        1
                    })
                    % count,
                cx,
            ),
            "up" | "down" | "left" | "right" => {
                let (dx, dy) = match key {
                    "left" => (-1., 0.),
                    "right" => (1., 0.),
                    "up" => (0., -1.),
                    _ => (0., 1.),
                };
                let here = self.choices[self.selected].target;
                let next = self
                    .choices
                    .iter()
                    .enumerate()
                    .filter_map(|(index, choice)| {
                        let x = choice.target.x - here.x;
                        let y = choice.target.y - here.y;
                        (dx * x + dy * y > 0.).then_some((index, x * x + y * y))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((index, _)) = next {
                    self.choose(index, cx);
                } else if key == "up" || key == "down" {
                    // In a horizontal layout the vertical keys still browse the list.
                    let offset = if key == "up" { count - 1 } else { 1 };
                    self.choose((self.selected + offset) % count, cx);
                }
            }
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for DestinationPicker {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("transfer-target-picker")
            .test_support()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("transfer-target-list")
                    .max_h(win.viewport_size().height * 0.44)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(self.choices.iter().enumerate().map(|(index, choice)| {
                        let tab = choice.target.tab;
                        let title = format!("{}  {}", choice.target.arrow(), choice.title);
                        Button::new(("transfer-target", tab))
                            .w_full()
                            .ghost()
                            .justify_start()
                            .selected(self.selected == index)
                            .accessibility_label(title.clone())
                            .tooltip(title.clone())
                            .child(div().min_w_0().truncate().child(title))
                            .on_click(cx.listener(move |picker, _, win, cx| {
                                picker.finish(Some(index), win, cx)
                            }))
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label("transfer.copy.choose_keys")),
            )
    }
}
