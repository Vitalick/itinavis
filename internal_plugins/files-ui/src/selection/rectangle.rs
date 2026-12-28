use super::*;
use gpui_kit::base::ElementExt;
use std::{cell::RefCell, rc::Rc};

#[derive(Default, Clone)]
pub(crate) struct SelectionBounds(Rc<RefCell<VisibleItems>>);

#[derive(Default)]
struct VisibleItems {
    viewport: Bounds<Pixels>,
    items: Vec<(Option<usize>, Bounds<Pixels>)>,
}

pub(super) struct Rectangle {
    start: Point<Pixels>,
    area: Option<Bounds<Pixels>>,
    keep_marks: bool,
    added: HashSet<usize>,
}

impl FilePane {
    pub(crate) fn context_menu_anchor(&self) -> Option<Point<Pixels>> {
        let visible = self.table.selection_bounds.0.borrow();
        if self.cursor_path().is_none() {
            return Some(visible.viewport.center());
        }
        visible.items.iter().find_map(|&(index, bounds)| {
            (Some(index.map_or(Row::Parent, Row::Entry)) == self.selected
                && bounds.intersects(&visible.viewport))
            .then(|| bounds.intersect(&visible.viewport).bottom_left())
        })
    }

    // All layouts, including the horizontal gallery and variable-width brief
    // columns, report the actual rendered cells. Padding between tiles stays empty.
    pub(crate) fn measure_selection_item(
        &self,
        item: Stateful<Div>,
        index: Option<usize>,
    ) -> Stateful<Div> {
        let bounds = self.table.selection_bounds.clone();
        item.on_prepaint(move |area, _, _| bounds.0.borrow_mut().items.push((index, area)))
    }

    pub(crate) fn rectangle_selection(
        &self,
        list: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let bounds = self.table.selection_bounds.clone();
        list.on_prepaint(move |area, _, _| {
            let mut visible = bounds.0.borrow_mut();
            visible.items.clear();
            visible.viewport = area;
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|pane, e: &MouseDownEvent, _, cx| {
                pane.gestures.rectangle = None;
                if !pane.ready()
                    || pane.rename.is_some()
                    || pane.nested_map_selection()
                    || pane
                        .table
                        .selection_bounds
                        .0
                        .borrow()
                        .items
                        .iter()
                        .any(|(_, bounds)| bounds.contains(&e.position))
                {
                    return;
                }
                pane.gestures.reset_range();
                pane.gestures.rectangle = Some(Rectangle {
                    start: e.position,
                    area: None,
                    keep_marks: e.modifiers.control
                        || (cx.platform_info().is_mac() && e.modifiers.platform),
                    added: HashSet::new(),
                });
            }),
        )
    }

    fn drag_rectangle(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(mut drag) = self.gestures.rectangle.take() else {
            return;
        };
        let bounds = self.table.selection_bounds.clone();
        let visible = bounds.0.borrow();
        let rect = Bounds::from_corners(drag.start.min(&to), drag.start.max(&to))
            .intersect(&visible.viewport);
        if drag.area.is_none() {
            if rect.size.width.max(rect.size.height) < px(3.) {
                self.gestures.rectangle = Some(drag);
                return;
            }
            if !drag.keep_marks {
                self.marked.clear();
                self.marked_size = Default::default();
                self.gestures.last_mark = None;
            }
        }
        let mut added = HashSet::new();
        for &(i, area) in &visible.items {
            let Some(i) = i.filter(|_| area.intersects(&rect)) else {
                continue;
            };
            if drag.added.remove(&i) || self.set_mark(i, true) {
                added.insert(i);
            }
        }
        for i in drag.added {
            self.set_mark(i, false);
        }
        drag.added = added;
        drag.area = Some(rect);
        self.gestures.rectangle = Some(drag);
        cx.emit(PaneEvent::Selection);
        cx.notify();
    }

    pub(crate) fn selection_overlay(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let area = self.gestures.rectangle.as_ref().and_then(|r| r.area);
        canvas(
            |_, _, _| (),
            move |_, _, win, cx| {
                if let Some(area) = area {
                    let color = cx.theme().link;
                    win.paint_quad(quad(
                        area,
                        px(0.),
                        color.opacity(0.14),
                        px(1.),
                        color,
                        BorderStyle::Solid,
                    ));
                }
                // Continue to receive motion and release outside the pane, even if a
                // child under the pointer consumes its own pointer events.
                let moving = owner.clone();
                win.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture()
                        && let Some(pane) = moving.upgrade()
                        && pane.read(cx).gestures.rectangle.is_some()
                    {
                        pane.update(cx, |p, cx| {
                            if e.pressed_button == Some(MouseButton::Left) {
                                p.drag_rectangle(e.position, cx);
                            } else {
                                p.gestures.rectangle = None;
                                cx.notify();
                            }
                        });
                    }
                });
                win.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase.capture()
                        && e.button == MouseButton::Left
                        && let Some(pane) = owner.upgrade()
                        && pane.read(cx).gestures.rectangle.is_some()
                    {
                        pane.update(cx, |p, cx| {
                            p.drag_rectangle(e.position, cx);
                            p.gestures.rectangle = None;
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
