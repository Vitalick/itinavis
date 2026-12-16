//! GPUI's drag is application-wide, but tab and group ids are local to a
//! workspace. Resolve the drop once, before GPUI clears the drag on mouse-up.
use super::*;
use crate::tabs::windows::{Release, Target};

impl DockDrag {
    fn finish(cx: &mut App) {
        // GPUI may hold onto the rendered badge until the next frame, which
        // won't arrive if this window just sent its final tab elsewhere.
        #[cfg(windows)]
        if let Some(badge) = cx.global::<Self>().badge.upgrade() {
            badge.update(cx, |b, _| b.placeholder = None);
        }
        Self::show_target(None, cx);
    }

    pub(super) fn show_target(next: Option<(AnyWindowHandle, Bounds<Pixels>)>, cx: &mut App) {
        let Some(drag) = cx.try_global::<Self>() else {
            return;
        };
        let old = drag.foreign.replace(next);
        if old == next {
            return;
        }
        if old.is_some() != next.is_some()
            && let Some(source) = Target::for_handle(drag.origin, cx)
        {
            cx.notify(source.owner.entity_id());
        }
        for (window, _) in old.into_iter().chain(next) {
            if let Some(target) = Target::for_handle(window, cx) {
                cx.notify(target.owner.entity_id());
            }
        }
    }

    fn destination(win: &mut Window, p: Point<Pixels>, cx: &mut App) -> Release {
        if win.window_handle() == cx.global::<Self>().origin {
            Release::resolve(win, p, cx)
        } else if let Some(target) = Target::for_handle(win.window_handle(), cx) {
            target.at(p, win, cx)
        } else {
            Release::Here
        }
    }
}

impl Workspace {
    #[cfg(all(test, windows))]
    pub(in crate::tabs) fn drag_placeholder_visible(cx: &App) -> bool {
        cx.try_global::<DockDrag>()
            .and_then(|d| d.badge.upgrade())
            .is_some_and(|b| {
                b.read(cx)
                    .placeholder
                    .as_ref()
                    .is_some_and(placeholder::Placeholder::visible)
            })
    }

    pub(crate) fn cancel_tab_capture(win: &mut Window, cx: &mut App) {
        if cx.has_active_drag()
            && cx
                .try_global::<DockDrag>()
                .is_some_and(|d| d.origin == win.window_handle() && d.badge.upgrade().is_some())
        {
            DockDrag::finish(cx);
            cx.stop_active_drag(win);
        }
    }

    pub(crate) fn window_tab_events(&self, root: Div, cx: &Context<Self>) -> Div {
        #[cfg(target_os = "macos")]
        let root = root.capture_key_down(crate::macos::key);
        root.on_drag_move::<Drag>(|event, win, cx| {
            if event.event.pressed_button != Some(MouseButton::Left) {
                Self::cancel_tab_capture(win, cx);
                return;
            }
            if let Drag::Tab(_) = event.drag(cx) {
                #[cfg(windows)]
                if let Some(badge) = cx.global::<DockDrag>().badge.upgrade() {
                    let p = event.event.position;
                    let outside = !Bounds::new(Point::default(), win.viewport_size()).contains(&p);
                    if outside || badge.read(cx).placeholder.is_some() {
                        badge.update(cx, |b, cx| {
                            if outside {
                                placeholder::Placeholder::follow(
                                    &mut b.placeholder,
                                    win,
                                    p,
                                    cx.theme().is_dark(),
                                );
                            } else {
                                b.placeholder = None;
                            }
                        });
                    }
                }
                let next = match DockDrag::destination(win, event.event.position, cx) {
                    Release::Window(target, _, area) => Some((target.handle, area)),
                    _ => None,
                };
                DockDrag::show_target(next, cx);
            }
        })
        .capture_any_mouse_up(cx.listener(Self::finish_window_drag))
        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_window_drag))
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
        if here && Bounds::new(Point::default(), win.viewport_size()).contains(&e.position) {
            DockDrag::finish(cx);
            return; // Normal in-window split, merge or reorder.
        }
        let source = drag.source;
        let drop = if here {
            Release::resolve(win, e.position, cx)
        } else if let Some(target) = Target::for_handle(win.window_handle(), cx) {
            let (to, area) = self.landing(e.position, win.viewport_size());
            Release::Window(target, to, area)
        } else {
            Release::Here
        };
        DockDrag::finish(cx);
        cx.stop_active_drag(win);
        cx.stop_propagation();
        let Drag::Tab(tab) = source else { return };
        if here {
            match drop {
                Release::Outside(pos) => self.new_window_at(Some(tab), pos, win, cx),
                Release::Window(target, to, _) => {
                    self.transfer_to_window(tab, &target, to, win, cx)
                }
                Release::Here => {}
            }
        } else if let Release::Window(target, to, _) = drop
            && let Some(source) = Target::for_handle(origin, cx)
        {
            // On platforms forwarding the release to the destination, wait
            // until it is no longer borrowed before opening it for transfer.
            cx.defer(move |cx| {
                let _ = origin.update(cx, |_, win, cx| {
                    let _ = source.owner.update(cx, |w, cx| {
                        w.transfer_to_window(tab, &target, to, win, cx);
                    });
                    win.refresh();
                });
            });
        }
    }
}
