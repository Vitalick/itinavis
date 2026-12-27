//! GPUI's drag is application-wide, but tab and group ids are local to a
//! workspace. Resolve the drop once, before GPUI clears the drag on mouse-up.
use super::*;
use crate::tabs::windows::{Landing, Release, Target};

impl DockDrag {
    fn finish(cx: &mut App) {
        if matches!(cx.global::<Self>().source, Drag::Group(_)) {
            motion::pane_drag_cursor(false);
        }
        // GPUI may hold onto the rendered badge until the next frame, which
        // won't arrive if this window just sent its final tab elsewhere.
        if let Some(badge) = cx.global::<Self>().badge.upgrade() {
            badge.update(cx, |b, cx| {
                b.close_preview(cx);
                b.whole = None;
            });
        }
        Self::show_target(None, cx);
    }

    pub(super) fn show_target(next: Option<ForeignTarget>, cx: &mut App) {
        let Some(drag) = cx.try_global::<Self>() else {
            return;
        };
        let old = drag.foreign.replace(next);
        if old == next {
            return;
        }
        if old.and_then(|t| t.insertion.map(|(group, _)| (t.handle, group)))
            != next.and_then(|t| t.insertion.map(|(group, _)| (t.handle, group)))
        {
            drag.foreign_receivers.borrow_mut().clear();
        }
        let origin = drag.origin;
        // The source has pointer capture. The receiving window draws the
        // badge in its own overlay, independently of the workspace below it.
        cx.notify(drag.badge.entity_id());
        if old.is_some() != next.is_some()
            && let Some(source) = Target::for_handle(origin, cx)
        {
            cx.notify(source.owner.entity_id());
        }
        if old.map(|t| (t.handle, t.insertion)) == next.map(|t| (t.handle, t.insertion)) {
            return;
        }
        for window in old.into_iter().chain(next) {
            if let Some(target) = Target::for_handle(window.handle, cx) {
                cx.notify(target.owner.entity_id());
            }
        }
    }

    fn resolve(win: &Window, p: Point<Pixels>, cx: &mut App) -> Release {
        let drag = cx.global::<Self>();
        let preview = drag
            .badge
            .upgrade()
            .and_then(|b| b.read(cx).detach.as_ref()?.handle());
        Release::resolve(win, p, drag.whole_window, preview, cx)
    }

    pub(super) fn follow(win: &mut Window, p: Point<Pixels>, cx: &mut App) {
        let drag = cx.global::<Self>();
        let Some(badge) = drag.badge.upgrade() else {
            return;
        };
        let pane = matches!(drag.source, Drag::Group(_));
        if pane {
            motion::pane_drag_cursor(true);
        }
        let single = matches!(drag.source, Drag::Tab(_)) && drag.moving.len() == 1;
        let local = drag.origin == win.window_handle();
        let drop = if local {
            if let Some(whole) = &badge.read(cx).whole
                && !whole.accept_drag_move()
            {
                return;
            }
            Self::resolve(win, p, cx)
        } else if let Some(target) = Target::for_handle(win.window_handle(), cx) {
            target.at(p, win, cx)
        } else {
            return;
        };
        badge.update(cx, |b, cx| {
            if let Some(whole) = &mut b.whole {
                let over_target = matches!(drop, Release::Window(..));
                whole.set_over_target(over_target);
                if local && !over_target {
                    whole.follow(win, p);
                }
            } else if let Release::Outside(Some(pos)) = drop {
                b.show_preview(pos, win, cx);
            } else {
                b.close_preview(cx);
            }
        });
        Self::show_target(
            match drop {
                Release::Window(target, to, area, pointer) => Some(ForeignTarget {
                    insertion: to
                        .filter(|_| single && area.size.width == windows::INSERTION_WIDTH)
                        .map(|to| (to.group, to.before)),
                    handle: target.handle,
                    area: if pane && area.size.width == windows::INSERTION_WIDTH {
                        to.and_then(|to| {
                            target
                                .owner
                                .upgrade()?
                                .read(cx)
                                .window_areas
                                .bounds(to.group)
                        })
                        .unwrap_or(area)
                    } else {
                        area
                    },
                    pointer,
                }),
                _ => None,
            },
            cx,
        );
    }
}

impl Workspace {
    pub(crate) fn cancel_tab_capture(win: &mut Window, cx: &mut App) -> bool {
        if cx.has_active_drag()
            && cx
                .try_global::<DockDrag>()
                .is_some_and(|d| d.origin == win.window_handle() && d.badge.upgrade().is_some())
        {
            if let Some(badge) = cx.global::<DockDrag>().badge.upgrade()
                && let Some(whole) = &badge.read(cx).whole
            {
                whole.restore(win);
            }
            DockDrag::finish(cx);
            return cx.stop_active_drag(win);
        }
        false
    }

    pub(crate) fn window_tab_events(&self, root: Div, cx: &Context<Self>) -> Div {
        motion::capture_window_keys(root)
            .on_drag_move::<Drag>(|event, win, cx| {
                if event.event.pressed_button != Some(MouseButton::Left) {
                    Self::cancel_tab_capture(win, cx);
                    return;
                }
                DockDrag::follow(win, event.event.position, cx);
            })
            .capture_any_mouse_up(cx.listener(Self::finish_window_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_window_drag))
    }

    pub(in crate::tabs) fn transfer_drag(
        &mut self,
        source: Drag,
        target: &Target,
        to: Option<Landing>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match source {
            Drag::Tab(tab) => self.transfer_to_window(tab, target, to, win, cx),
            Drag::Group(group) => self.transfer_pane_to_window(group, target, to, win, cx),
        }
    }

    fn finish_window_drag(&mut self, e: &MouseUpEvent, win: &mut Window, cx: &mut Context<Self>) {
        if e.button != MouseButton::Left || !cx.has_active_drag() {
            return;
        }
        let Some(drag) = cx
            .try_global::<DockDrag>()
            .filter(|drag| drag.badge.upgrade().is_some())
        else {
            return;
        };
        let origin = drag.origin;
        let here = origin == win.window_handle();
        let whole = drag.whole_window;
        if here
            && !whole
            && Bounds::new(Point::default(), win.viewport_size()).contains(&e.position)
        {
            DockDrag::finish(cx);
            return; // Normal in-window split, merge or reorder.
        }
        let source = drag.source;
        let drop = if here {
            DockDrag::resolve(win, e.position, cx)
        } else if let Some(target) = Target::for_handle(win.window_handle(), cx) {
            let (to, area) = self.landing(e.position, win.viewport_size());
            Release::Window(target, to, area, e.position)
        } else {
            Release::Here
        };
        let preview = if here && let Release::Outside(position) = drop {
            cx.global::<DockDrag>()
                .badge
                .upgrade()
                .and_then(|badge| badge.update(cx, |b, cx| b.detach.take()?.release(position, cx)))
        } else {
            None
        };
        DockDrag::finish(cx);
        cx.stop_active_drag(win);
        cx.stop_propagation();
        if here {
            match drop {
                Release::Outside(_) if whole => {}
                Release::Outside(pos) => {
                    if let Some(handle) = preview {
                        self.drop_into_preview(source, handle, win, cx);
                    } else {
                        let position = pos.map(|pos| {
                            pos.released_at(
                                pos.initial_grab(win.rem_size(), self.settings.tab_bar.bottom),
                            )
                        });
                        self.new_window_at(Some(source), position, win, cx);
                    }
                }
                Release::Window(target, to, ..) => self.transfer_drag(source, &target, to, win, cx),
                Release::Here => {}
            }
        } else if let Release::Window(target, to, ..) = drop
            && let Some(sender) = Target::for_handle(origin, cx)
        {
            // On platforms forwarding the release to the destination, wait
            // until it is no longer borrowed before opening it for transfer.
            cx.defer(move |cx| {
                let _ = origin.update(cx, |_, win, cx| {
                    let _ = sender.owner.update(cx, |w, cx| {
                        w.transfer_drag(source, &target, to, win, cx);
                    });
                    win.refresh();
                });
            });
        }
    }
}
