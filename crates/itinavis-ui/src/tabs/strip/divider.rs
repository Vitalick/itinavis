use super::*;
use grid::{Divider, Grid, Ratios};

struct Resize;
impl Render for Resize {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

// The persisted layout is untouched until release. Escape, losing activation or
// an invalid cut simply discards the preview.
pub(crate) struct DividerDrag {
    grid: Rc<Grid>,
    line: Divider,
    pointer: Point<Pixels>,
    bounds: Bounds<Pixels>,
    epoch: usize,
    isolated: bool,
    timer: Option<Task<()>>,
    held: bool,
    pub(super) preview: Option<(Layout, Ratios, f32)>,
}

impl DividerDrag {
    pub(super) fn applies(&self, epoch: usize, isolated: bool) -> bool {
        self.epoch == epoch && self.isolated == isolated
    }
    fn update(&mut self, position: Point<Pixels>, rem: Pixels) {
        self.timer.take();
        let delta = position - self.pointer;
        let (distance, extent) = if self.line.axis == SplitAxis::Columns {
            (delta.x, self.bounds.size.width)
        } else {
            (delta.y, self.bounds.size.height)
        };
        if extent > px(0.) {
            self.preview = self.grid.resize(
                self.line,
                distance / extent,
                (rem * 5. / extent).min(0.2),
                if self.held { rem * 0.5 / extent } else { 0. },
            );
        }
    }

    fn highlight(&self, cx: &App) -> impl IntoElement + use<> {
        let span = self.line.span;
        let at = self.preview.as_ref().map_or(self.line.at, |p| p.2);
        let band = div()
            .id("divider-segment")
            .test_support()
            .absolute()
            .bg(cx.theme().link);
        if self.line.axis == SplitAxis::Columns {
            band.left(relative(at))
                .top(relative(span.start))
                .h(relative(span.end - span.start))
                .w_1()
                .ml(-rems(0.125))
        } else {
            band.top(relative(at))
                .left(relative(span.start))
                .w(relative(span.end - span.start))
                .h_1()
                .mt(-rems(0.125))
        }
    }
}

impl Workspace {
    pub(super) fn divider_handle(
        &self,
        key: PaneId,
        axis: SplitAxis,
        ratio: f32,
        frame: &LayoutFrame,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let grid = frame.grid.clone();
        let viewport = frame.viewport.clone();
        let isolated = frame.isolated;
        let columns = axis == SplitAxis::Columns;
        let owner = cx.weak_entity();
        div()
            .id(("divider", key))
            .test_support()
            .absolute()
            .occlude()
            .when(columns, |d| {
                d.h_full()
                    .w_2()
                    .left(relative(ratio))
                    .ml(-rems(0.25))
                    .cursor(CursorStyle::ResizeLeftRight)
            })
            .when(!columns, |d| {
                d.w_full()
                    .h_2()
                    .top(relative(ratio))
                    .mt(-rems(0.25))
                    .cursor(CursorStyle::ResizeUpDown)
            })
            .flex()
            .items_center()
            .justify_center()
            .when(self.divider.as_ref().is_none_or(|d| !d.held), |d| {
                d.hover(|style| style.bg(cx.theme().link.opacity(0.25)))
            })
            .child(
                div()
                    .bg(cx.theme().border)
                    .when(columns, |d| d.h_full().w_px())
                    .when(!columns, |d| d.w_full().h_px()),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, e: &MouseDownEvent, win, cx| {
                    w.divider = None;
                    if e.click_count == 2 {
                        if isolated {
                            w.ratios.insert(key, 0.5);
                        } else {
                            equalize::adjacent(&w.layout, key, &mut w.ratios);
                        }
                        w.layout_epoch += 1;
                        win.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    let bounds = viewport.get();
                    let offset = e.position - bounds.origin;
                    let across = if columns {
                        offset.y / bounds.size.height
                    } else {
                        offset.x / bounds.size.width
                    };
                    let Some(line) = grid.divider(key, across, false) else {
                        return;
                    };
                    let timer = cx
                        .background_executor()
                        .timer(itinavis_files_ui::CONTEXT_HOLD);
                    let task = cx.spawn(async move |owner, cx| {
                        timer.await;
                        let _ = owner.update(cx, |w, cx| {
                            if let Some(drag) = &mut w.divider
                                && let Some(segment) = drag.grid.divider(key, across, true)
                            {
                                drag.held = true;
                                drag.line = segment;
                                cx.notify();
                            }
                        });
                    });
                    w.divider = Some(DividerDrag {
                        grid: grid.clone(),
                        line,
                        pointer: e.position,
                        bounds,
                        epoch: w.layout_epoch,
                        isolated,
                        timer: Some(task),
                        held: false,
                        preview: None,
                    });
                }),
            )
            .on_drag(Resize, move |_, _, win, cx| {
                let _ = owner.update(cx, |w, cx| {
                    if let Some(drag) = &mut w.divider {
                        drag.update(win.mouse_position(), win.rem_size());
                        cx.notify();
                    }
                });
                cx.new(|_| Resize)
            })
    }

    pub(super) fn grid_surface(
        &self,
        frame: &LayoutFrame,
        body: AnyElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let viewport = frame.viewport.clone();
        let owner = cx.weak_entity();
        div()
            .size_full()
            .relative()
            .on_prepaint(move |bounds, _, _| viewport.set(bounds))
            .on_drag_move(cx.listener(|w, e: &DragMoveEvent<Resize>, win, cx| {
                if let Some(drag) = &mut w.divider {
                    drag.update(e.event.position, win.rem_size());
                    cx.notify();
                }
            }))
            .child(body)
            .when_some(self.divider.as_ref().filter(|drag| drag.held), |d, drag| {
                d.child(drag.highlight(cx))
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, win, _| {
                        win.on_mouse_event(move |e: &MouseUpEvent, phase, win, cx| {
                            if phase.capture()
                                && e.button == MouseButton::Left
                                && let Some(owner) = owner.upgrade()
                                && owner.read(cx).divider.is_some()
                            {
                                owner.update(cx, |w, cx| {
                                    let mut drag = w.divider.take().unwrap();
                                    if drag.timer.is_none() && drag.epoch == w.layout_epoch {
                                        drag.update(e.position, win.rem_size());
                                        if let Some((layout, ratios, _)) = drag.preview {
                                            if !drag.isolated {
                                                w.layout = layout;
                                            }
                                            w.ratios.extend(ratios);
                                            w.layout_epoch += 1;
                                        }
                                    }
                                    cx.notify();
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }
}
