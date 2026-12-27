use super::*;
mod rectangle;
use gpui_kit::component::menu::ShowContextMenu;
pub(super) use rectangle::SelectionBounds;

#[derive(Default)]
pub(super) struct Gestures {
    rectangle: Option<rectangle::Rectangle>,
    range: Option<MarkRange>,
    last_mark: Option<usize>,
    drag: Option<RightDrag>,
}

impl Gestures {
    pub(super) fn hold_progress(&self) -> Option<impl IntoElement + use<>> {
        let drag = self.drag.as_ref()?;
        drag.hold.as_ref()?;
        let ring = gpui_kit::component::progress::ProgressCircle::new("context-progress")
            .small()
            .with_animation("context-hold", Animation::new(CONTEXT_HOLD), |d, t| {
                d.value(t * 100.)
            });
        Some(deferred(
            anchored()
                .position(drag.position + point(px(12.), px(12.)))
                .child(ring),
        ))
    }

    pub(super) fn reset_range(&mut self) {
        self.rectangle = None;
        self.range = None;
        self.drag = None;
    }
}

pub const CONTEXT_HOLD: Duration = Duration::from_millis(550);

struct RightDrag {
    position: Point<Pixels>,
    last: usize,
    mark: bool,
    folders: Vec<PathBuf>,
    hold: Option<Task<()>>,
}

#[derive(Default)]
struct MarkRange {
    anchor: usize,
    span: Range<usize>,
    // Retraction must leave earlier, independent marks intact.
    added: HashSet<usize>,
}

fn outside(a: &Range<usize>, b: &Range<usize>) -> impl Iterator<Item = usize> + use<> {
    (a.start..a.end.min(b.start)).chain(a.start.max(b.end)..a.end)
}

impl FilePane {
    /// The caller has mapped the destination into this pane's path space.
    /// F5 availability is checked while rendering, so avoid cloning the selection.
    pub fn selection_conflicts_with(&self, destination: &Path) -> bool {
        if self.branch_view() {
            // A flat listing contains files from multiple real parents.
            let in_destination = |path: &Path| path.parent() == Some(destination);
            return if self.marked.is_empty() {
                self.current()
                    .is_some_and(|item| in_destination(&item.path))
            } else {
                self.marked.iter().any(|path| in_destination(path))
            };
        }
        // Only a selected directory can be an ancestor of a writable folder.
        if self.marked.is_empty() {
            self.current().is_some_and(|item| {
                item.kind == Kind::Folder && destination.starts_with(&item.path)
            })
        } else {
            destination
                .ancestors()
                .any(|path| self.marked.contains(path))
        }
    }

    fn set_mark(&mut self, i: usize, mark: bool) -> bool {
        let Some(entry) = self.entries.get(i) else {
            return false;
        };
        if entry.kind == Kind::Other || self.marked.contains(&entry.path) == mark {
            return false;
        }
        if mark {
            self.marked.insert(entry.path.clone());
            self.marked_size.add(entry.size);
        } else {
            self.marked.remove(&entry.path);
            self.marked_size.remove(entry.size);
        }
        true
    }

    pub(super) fn toggle_mark(&mut self, i: usize) {
        self.gestures.reset_range();
        let mark = !self.marked.contains(&self.entries[i].path);
        self.gestures.last_mark = mark.then_some(i);
        self.set_mark(i, mark);
    }

    // Position zero denotes [..] whether or not that row is visible. The
    // half-open span converted from two positions only contains real entries.
    fn cursor_position(&self) -> usize {
        match self.selected {
            Some(Row::Entry(i)) => i + 1,
            _ => 0,
        }
    }

    fn extend(
        &mut self,
        cx: &mut Context<Self>,
        move_cursor: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        self.interrupt_navigation(cx);
        if !self.ready() || self.nested_map_selection() {
            return;
        }
        let previous = self.cursor_position();
        let mut range = self.gestures.range.take().unwrap_or_else(|| MarkRange {
            anchor: previous,
            ..Default::default()
        });
        move_cursor(self, cx);
        let target = self.cursor_position();
        let span = range.anchor.min(target).saturating_sub(1)..range.anchor.max(target);
        for i in outside(&range.span, &span) {
            if range.added.remove(&i) {
                self.set_mark(i, false);
            }
        }
        for i in outside(&span, &range.span) {
            if self.set_mark(i, true) {
                range.added.insert(i);
            }
        }
        range.span = span;
        self.gestures.range = Some(range);
        // A cursor move already emits Selection and requests a redraw.
        if target == previous {
            cx.emit(PaneEvent::Selection);
            cx.notify();
        }
    }

    pub(super) fn extend_to(&mut self, row: Row, cx: &mut Context<Self>) {
        self.extend(cx, |p, cx| p.choose(row, cx));
    }

    pub fn extend_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.extend(cx, |p, cx| p.step(delta, cx));
    }

    pub fn extend_side(&mut self, right: bool, cx: &mut Context<Self>) {
        if self.brief() {
            self.extend(cx, |p, cx| p.step_column(right, cx));
        } else {
            self.extend_selection(if right { 1 } else { -1 }, cx);
        }
    }

    pub fn mark_range(&mut self, cx: &mut Context<Self>) {
        self.interrupt_navigation(cx);
        if !self.ready() || self.nested_map_selection() {
            return;
        }
        if self.gestures.range.is_none() {
            if let Some(i) = self.gestures.last_mark {
                self.gestures.range = Some(MarkRange {
                    anchor: i + 1,
                    ..Default::default()
                });
            } else if let Some(Row::Entry(i)) = self.selected {
                self.gestures.last_mark = Some(i);
            }
        }
        self.extend(cx, |_, _| {});
    }

    pub fn page(&mut self, down: bool, extend: bool, cx: &mut Context<Self>) {
        let rows = if self.layout() != FileLayout::List && !self.is_computer() {
            self.tile_page()
        } else if self.brief() {
            self.brief_page_size()
        } else {
            let scroll = self.scroll.0.borrow();
            scroll
                .last_item_size
                .map_or(1, |sz| {
                    (scroll.base_handle.bounds().size.height / sz.item.height.max(px(1.))).floor()
                        as usize
                })
                .max(1)
        } as isize;
        let delta = if down { rows } else { -rows };
        if extend {
            self.extend_selection(delta, cx);
        } else {
            self.step(delta, cx);
        }
    }

    pub fn open_context(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.is_computer() {
            self.computer_context(win, cx);
            return;
        }
        self.interrupt_navigation(cx);
        if !self.ready() || self.nested_map_selection() {
            return;
        }
        self.gestures.reset_range();
        // Scrolling with the mouse can leave the keyboard cursor outside
        // the virtual list. Paint its row before dispatching to its menu.
        if let Some(entry) = self.current()
            && self.context_menu_anchor().is_none()
        {
            let path = entry.path.clone();
            let pane = cx.weak_entity();
            let focus = win.focused(cx);
            self.scroll_to_cursor();
            cx.notify();
            let show = move |win: &mut Window, cx: &mut App| {
                if win.focused(cx) != focus {
                    return;
                }
                let _ = pane.update(cx, |p, cx| {
                    if p.ready()
                        && !p.nested_map_selection()
                        && p.current().is_some_and(|e| e.path == path)
                    {
                        p.show_cursor_menu(win, cx);
                    }
                });
            };
            // GPUI runs frame callbacks before drawing the newly visible rows.
            win.on_next_frame(move |win, _| win.on_next_frame(show));
            return;
        }
        self.show_cursor_menu(win, cx);
    }

    fn show_cursor_menu(&self, win: &mut Window, cx: &mut Context<Self>) {
        // The background trigger handles the folder menu itself.
        if let Some(entry) = self.current()
            && self.system_menu(Some(&entry.path), win, cx)
        {
            return;
        }
        self.cursor_menu.dispatch_action(&ShowContextMenu, win, cx);
    }

    pub(super) fn start_right(
        &mut self,
        i: usize,
        position: Point<Pixels>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.ready() || i >= self.entries.len() {
            return;
        }
        // The right-button gesture consumes mouse-down before the workspace
        // can move keyboard focus away from a terminal or text field.
        cx.emit(PaneEvent::FocusList);
        self.select(i, cx);
        // Delay the first toggle until a release or a drag. A long press
        // opens the same menu as Shift+F10 without modifying any marks.
        let timer = cx.background_executor().timer(CONTEXT_HOLD);
        let path = self.entries[i].path.clone();
        let hold = cx.spawn_in(win, async move |pane, cx| {
            timer.await;
            let _ = pane.update_in(cx, |p, win, cx| {
                p.gestures.reset_range();
                cx.notify();
                if p.ready() && p.current().is_some_and(|e| e.path == path) {
                    p.open_context(win, cx);
                }
            });
        });
        cx.notify();
        self.gestures.drag = Some(RightDrag {
            position,
            last: i,
            mark: !self.marked.contains(&self.entries[i].path),
            folders: Vec::new(),
            hold: Some(hold),
        });
    }

    pub(super) fn drag_right(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.gestures.drag.as_ref().is_none_or(|d| d.last == i) || i >= self.entries.len() {
            return;
        }
        let Some(mut drag) = self.gestures.drag.take() else {
            return;
        };
        drag.hold = None;
        for j in i.min(drag.last)..=i.max(drag.last) {
            if self.set_mark(j, drag.mark) && drag.mark && self.entries[j].kind == Kind::Folder {
                drag.folders.push(self.entries[j].path.clone());
            }
        }
        self.select(i, cx);
        self.gestures.last_mark = drag.mark.then_some(i);
        drag.last = i;
        self.gestures.drag = Some(drag);
    }

    pub(super) fn finish_right(&mut self, cx: &mut Context<Self>) {
        let Some(mut drag) = self.gestures.drag.take() else {
            return;
        };
        if drag.hold.is_some() {
            self.mark(cx);
            if let Some(entry) = self.current().filter(|e| e.kind == Kind::Folder) {
                drag.folders.push(entry.path.clone());
            }
        }
        // A size result can re-sort the rows. Finish the gesture before
        // starting any scans, and keep paths rather than row indices.
        self.measure_marked_folders(drag.folders, cx);
    }
}
