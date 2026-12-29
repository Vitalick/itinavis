use super::*;
use crate::settings::TabWidth;
use gpui_kit::{
    AnyWindowHandle, Bounds, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, PlatformInput, Point, component::ActiveTheme, point, size,
};
use std::time::Duration;

mod grid;

struct Strip {
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
    _temp: tempfile::TempDir,
}

// Equal widths can round to a different physical pixel when slot ownership
// changes. Compare both edges so the tolerance cannot hide a shifted row.
fn assert_same_slots<const N: usize>(actual: [Bounds<Pixels>; N], expected: [Bounds<Pixels>; N]) {
    for (a, b) in actual.into_iter().zip(expected) {
        assert!(
            (a.left() - b.left()).abs() <= px(1.) && (a.right() - b.right()).abs() <= px(1.),
            "dropped {a:?}, preview {b:?}"
        );
    }
}

fn assert_dragged_tab_absent(win: &Window, id: usize) {
    assert!(
        win.try_find(("tab", id)).is_none() && win.try_find(("tab-hidden", id)).is_none(),
        "tab {id} is still visible in the source pane during a cross-pane drag"
    );
}

impl Strip {
    async fn new(cx: &mut TestAppContext, count: usize) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let folder = Location {
            source: Arc::new(LocalFiles),
            path: temp.path().into(),
        };
        let (window, workspace) = cx
            .update(|cx| {
                gpui_kit::init(cx);
                cx.set_reduce_motion(false);
                bind_keys(cx);
                gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                    cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
                })
            })
            .await
            .unwrap();
        cx.simulate_window_resize(window, size(px(1520.), px(700.)));
        cx.update_window(window, |_, win, cx| {
            win.activate_window();
            workspace.update(cx, |w, cx| {
                w.settings.show_tabs = true;
                w.settings.tab_bar.hide_single = false;
                for id in 0..count {
                    if id > 0 {
                        w.create_tab(w.active, None, win, cx);
                    }
                    let name = ["A", "A longer folder name", "Third", "Work"][id % 4];
                    w.files.get_mut(&id).unwrap().title = Some(name.into());
                }
                w.select_tab(0, win, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        Self {
            window,
            workspace,
            _temp: temp,
        }
    }

    fn frame<R>(
        &self,
        cx: &mut TestAppContext,
        ms: u64,
        read: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        cx.background_executor
            .advance_clock(Duration::from_millis(ms));
        cx.update_window(self.window, |_, win, cx| {
            win.render_frame(cx);
            read(win, cx)
        })
        .unwrap()
    }

    fn tabs<const N: usize>(
        &self,
        cx: &mut TestAppContext,
        ms: u64,
        ids: [usize; N],
    ) -> [Bounds<Pixels>; N] {
        self.frame(cx, ms, |win, _| {
            ids.map(|id| win.find(("tab", id)).bounds())
        })
    }

    fn begin(&self, cx: &mut TestAppContext, position: Point<Pixels>) {
        self.frame(cx, 0, |win, cx| {
            win.simulate_mouse_move(position, cx);
            win.render_frame(cx);
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        });
    }

    fn drag(&self, cx: &mut TestAppContext, position: Point<Pixels>) {
        self.frame(cx, 0, |win, cx| {
            win.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    pressed_button: Some(MouseButton::Left),
                    position,
                    ..Default::default()
                }),
                cx,
            );
            // First measure the pointer against the original slots, then
            // draw the first frame of the new preview without moving again.
            win.render_frame(cx);
            win.render_frame(cx);
            assert!(cx.has_active_drag());
        });
    }

    fn release(&self, cx: &mut TestAppContext, position: Point<Pixels>) {
        self.release_and_check(cx, position, |_, _| {});
    }

    fn release_and_check(
        &self,
        cx: &mut TestAppContext,
        position: Point<Pixels>,
        check: impl FnOnce(&mut Window, &mut App),
    ) {
        self.frame(cx, 0, |win, cx| {
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            check(win, cx);
        });
        cx.run_until_parked();
        cx.update(|cx| assert!(!cx.has_active_drag()));
    }

    fn order(&self, cx: &mut TestAppContext, group: usize) -> Vec<usize> {
        cx.update(|cx| self.workspace.read(cx).groups[&group].tabs.clone())
    }
}

#[gpui_kit::test]
async fn preview_spans_opposite_panes_and_restores_offset_dividers(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 4).await;
    strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.move_tab(2, 0, None, Placement::Below, win, cx);
            w.move_tab(1, 0, None, Placement::Right, win, cx);
            w.move_tab(3, w.group(2), None, Placement::Right, win, cx);
            w.ratios.insert(w.group(1), 0.58);
            w.ratios.insert(w.group(3), 0.4);
            w.select_tab(1, win, cx);
        });
    });
    let bounds = |win: &Window, cx: &App, id| {
        win.find(("pane", strip.workspace.read(cx).group(id)))
            .bounds()
    };
    let before = strip.frame(cx, 0, |win, cx| [0, 1, 2, 3].map(|id| bounds(win, cx, id)));
    let check_numbers = |win: &Window, cx: &App, ids: &[usize]| {
        let w = strip.workspace.read(cx);
        for &id in ids {
            let grip = win.find(("grip", w.group(id)));
            let expected = format!(
                "{} {} · {}",
                itinavis::label("command.dispatch.pane"),
                id + 1,
                itinavis::label("pane.drag")
            );
            assert_eq!(grip.label(), Some(expected.as_str()));
        }
    };
    assert!(before[1].left() > before[3].left());
    strip.frame(cx, 0, |_, cx| {
        strip.workspace.update(cx, |w, cx| w.toggle_preview(cx))
    });
    strip.frame(cx, 0, |win, cx| {
        let view = win.find("preview-area").bounds();
        assert_eq!(view.top(), before[0].top());
        assert_eq!(view.bottom(), before[2].bottom());
        assert_eq!(bounds(win, cx, 1).left(), bounds(win, cx, 3).left());
        assert_eq!(bounds(win, cx, 1).left(), before[1].left());
        check_numbers(win, cx, &[1, 3]);
        win.press("escape", cx);
    });
    strip.frame(cx, 0, |win, cx| {
        check_numbers(win, cx, &[0, 1, 2, 3]);
        strip.workspace.update(cx, |w, cx| {
            w.select_tab(0, win, cx);
            w.toggle_preview(cx);
        });
    });
    strip.frame(cx, 0, |win, cx| {
        assert!(win.find("preview-area").visible());
        check_numbers(win, cx, &[0, 2]);
        win.press("escape", cx);
    });
    strip.frame(cx, 0, |win, cx| {
        check_numbers(win, cx, &[0, 1, 2, 3]);
        assert_eq!([0, 1, 2, 3].map(|id| bounds(win, cx, id)), before)
    });
}

#[gpui_kit::test]
async fn dragging_a_pane_shows_its_number_and_a_tab_keeps_its_face(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 4).await;
    strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.move_tab(3, 0, None, Placement::Below, win, cx);
            w.select_tab(0, win, cx);
        });
    });
    let (grip, tab, target) = strip.frame(cx, 0, |win, _| {
        (
            win.find(("grip", 0usize)).bounds().center(),
            win.find(("tab", 1usize)).bounds(),
            win.find(("body", 0usize)).bounds().center(),
        )
    });
    strip.begin(cx, grip);
    strip.drag(cx, target);
    strip.frame(cx, 0, |win, cx| {
        assert_eq!(
            cx.active_drag_cursor_style(),
            Some(gpui_kit::CursorStyle::ClosedHand)
        );
        let title = format!("{} 1", itinavis::label("command.dispatch.pane"));
        assert_eq!(win.find("pane-drag-preview").label(), Some(title.as_str()));
        assert!(win.try_find(("floating-tab", 0usize)).is_none());
        win.press("escape", cx);
        assert!(cx.active_drag_cursor_style().is_none());
    });
    strip.release(cx, target);
    strip.begin(cx, tab.center());
    strip.drag(cx, point(tab.center().x + px(8.), tab.center().y + px(3.)));
    strip.frame(cx, 0, |win, _| {
        let moving = win.find(("floating-tab", 1usize)).bounds();
        assert!((moving.center().x - tab.center().x - px(8.)).abs() <= px(1.));
        assert!((moving.bottom() - tab.bottom()).abs() <= px(1.));
    });
    strip.drag(cx, target);
    strip.frame(cx, 0, |win, cx| {
        let preview = win.find(("floating-tab", 1usize));
        assert_eq!(preview.label(), Some("A longer folder name"));
        assert!(preview.bounds().size.width >= tab.size.width - px(1.));
        assert!(preview.bounds().contains(&target));
        assert!(win.try_find("pane-drag-preview").is_none());
        win.press("escape", cx);
    });
    strip.release(cx, target);
    assert_eq!(strip.order(cx, 0), [0, 1, 2]);
    strip.frame(cx, 0, |win, _| {
        assert!(win.try_find("tab-drag-title").is_none());
        assert!(win.find(("tab", 1usize)).visible());
    });
}

#[gpui_kit::test]
async fn window_preview_returns_cancels_and_promotes_without_reopening_tabs(
    cx: &mut TestAppContext,
) {
    let strip = Strip::new(cx, 4).await;
    cx.update(|cx| {
        strip.workspace.update(cx, |w, cx| {
            w.settings.command = true;
            w.groups.get_mut(&0).unwrap().set_marks(&[0, 2], 0);
            cx.notify();
        })
    });
    let [first] = strip.tabs(cx, 150, [0]);
    let outside = point(px(-115.), px(140.));
    for action in ["return", "escape", "drop"] {
        strip.begin(cx, first.center());
        strip.drag(cx, first.center() + point(px(12.), px(0.)));
        strip.drag(cx, outside);
        cx.run_until_parked();
        let other = cx.update(|cx| {
            assert_eq!(Workspace::workspaces(cx).count(), 1);
            assert_eq!(cx.windows().len(), 2);
            cx.windows()
                .into_iter()
                .find(|h| *h != strip.window)
                .unwrap()
        });
        cx.update_window(other, |_, win, cx| {
            win.render_frame(cx);
            let content = win.find("detached-content").bounds();
            let strip = win.find("detached-strip").bounds();
            assert!(strip.top() > px(0.) && strip.bottom() <= content.top());
            assert!(win.find("command-footer").bounds().top() >= content.bottom());
            assert!(win.find(("floating-tab", 0usize)).visible());
            assert!(win.find(("floating-tab", 2usize)).visible());
            assert!(win.try_find(("floating-tab", 1usize)).is_none());
        })
        .unwrap();
        assert_eq!(strip.order(cx, 0), [0, 1, 2, 3]);
        if action == "drop" {
            strip.release(cx, outside);
            assert_eq!(strip.order(cx, 0), [1, 3]);
            cx.update_window(other, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.try_find("detached-content").is_none());
                assert_eq!(Workspace::workspaces(cx).count(), 2);
                let target = Workspace::workspaces(cx)
                    .find(|w| w.entity_id() != strip.workspace.entity_id())
                    .unwrap();
                let group = target.read(cx).group(target.read(cx).active);
                assert!(win.find(("strip", group)).visible());
            })
            .unwrap();
            break;
        }
        if action == "return" {
            strip.drag(cx, first.center());
            cx.run_until_parked();
            cx.update(|cx| assert_eq!(cx.windows().len(), 1));
        }
        strip.frame(cx, 0, |win, cx| win.press("escape", cx));
        strip.release(cx, first.center());
        cx.update(|cx| assert_eq!(cx.windows().len(), 1));
        assert_eq!(strip.order(cx, 0), [0, 1, 2, 3]);
    }
}

#[gpui_kit::test]
async fn releasing_before_the_preview_opens_moves_the_pane_once(cx: &mut TestAppContext) {
    use gpui_kit::test::TestEventExt;

    let strip = Strip::new(cx, 2).await;
    let original = cx.update(|cx| strip.workspace.read(cx).files[&0].pane.entity_id());
    let [first] = strip.tabs(cx, 0, [0]);
    let outside = point(px(-115.), px(140.));
    strip.begin(cx, first.center());
    strip.frame(cx, 0, |win, cx| {
        // Release in the same update, before the queued preview can open.
        win.pointer_move(outside, Some(MouseButton::Left), cx);
        assert!(cx.has_active_drag());
        assert_eq!(cx.windows().len(), 1);
        win.pointer_up(outside, MouseButton::Left, cx);
    });
    cx.run_until_parked();
    assert_eq!(strip.order(cx, 0), [1]);
    cx.update(|cx| {
        assert_eq!(cx.windows().len(), 2);
        let target = Workspace::workspaces(cx)
            .find(|w| w != &strip.workspace)
            .unwrap();
        let moved = target.read(cx);
        assert_eq!(moved.files.len(), 1);
        assert_eq!(moved.files[&moved.active].pane.entity_id(), original);
    });
}

#[gpui_kit::test]
async fn closing_a_tab_while_its_window_opens_leaves_no_empty_window(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 2).await;
    strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.new_window(Some(0), win, cx);
            w.close_tab(0, win, cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(strip.order(cx, 0), [1]);
    cx.update(|cx| assert_eq!(cx.windows(), [strip.window]));
}

#[gpui_kit::test]
async fn releasing_outside_detaches_only_the_grabbed_tab_and_dropping_back_preserves_identity(
    cx: &mut TestAppContext,
) {
    let strip = Strip::new(cx, 2).await;
    let original = cx.update(|cx| strip.workspace.read(cx).files[&0].pane.entity_id());
    let [first, _] = strip.tabs(cx, 0, [0, 1]);
    let outside = point(px(-115.), px(140.));
    strip.begin(cx, first.center());
    strip.drag(cx, outside);
    strip.release(cx, outside);
    let detached = cx.update(|cx| {
        strip.workspace.update(cx, |w, cx| {
            assert_eq!(w.groups[&0].tabs, [1]);
            let mut windows = Workspace::other_workspaces(cx);
            assert_eq!(windows.len(), 1);
            let other = windows.pop().unwrap();
            let moved = other.read(cx);
            assert_eq!(moved.files.len(), 1);
            assert_eq!(moved.files[&moved.active].pane.entity_id(), original);
            other
        })
    });
    let handle = cx.update(|cx| {
        cx.windows()
            .into_iter()
            .find(|h| *h != strip.window)
            .unwrap()
    });
    let second = Strip {
        window: handle,
        workspace: detached,
        _temp: tempfile::tempdir().unwrap(),
    };
    let moved_id = cx.update(|cx| second.workspace.read(cx).active);
    let [tab] = second.tabs(cx, 0, [moved_id]);
    let [destination] = strip.tabs(cx, 0, [1]);
    let before = point(destination.left() + px(6.), destination.center().y);
    second.begin(cx, tab.center());
    second.drag(cx, tab.center() + point(px(12.), px(10.)));
    strip.release(cx, before);
    cx.update(|cx| {
        let w = strip.workspace.read(cx);
        assert_eq!(w.files.len(), 2);
        assert_eq!(w.groups[&0].tabs, [w.active, 1]);
        assert_eq!(w.files[&w.active].pane.entity_id(), original);
        assert!(second.workspace.read(cx).files.is_empty());
    });
}

#[gpui_kit::test]
async fn detaching_a_selection_preserves_the_order_focus_and_marks(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 5).await;
    let original = cx.update(|cx| {
        strip.workspace.update(cx, |w, cx| {
            w.groups.get_mut(&0).unwrap().set_marks(&[0, 2, 4], 0);
            cx.notify();
            [0, 2, 4].map(|id| w.files[&id].pane.entity_id())
        })
    });
    let [grab] = strip.tabs(cx, 150, [2]);
    let outside = point(px(-115.), px(140.));
    strip.begin(cx, grab.center());
    strip.drag(cx, outside);
    strip.release(cx, outside);
    assert_eq!(strip.order(cx, 0), [1, 3]);
    cx.update(|cx| {
        strip.workspace.update(cx, |w, cx| {
            assert!(w.groups[&0].marked.is_empty());
            assert!(w.groups[&0].tabs.contains(&w.active));
            let windows = Workspace::other_workspaces(cx);
            assert_eq!(windows.len(), 1);
            let target = windows[0].read(cx);
            let tabs = &target.groups[&target.group(target.active)];
            assert_eq!(
                tabs.tabs
                    .iter()
                    .map(|t| target.files[t].pane.entity_id())
                    .collect::<Vec<_>>(),
                original
            );
            assert_eq!(tabs.moving(target.active), tabs.tabs);
            assert_eq!(target.active, tabs.tabs[1]);
        })
    });
}

#[gpui_kit::test]
async fn closing_a_dragged_tab_cancels_the_pending_detach(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 2).await;
    let [tab] = strip.tabs(cx, 0, [0]);
    strip.begin(cx, tab.center());
    let outside = point(px(1800.), px(140.));
    strip.drag(cx, outside);
    strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| w.close_tab(0, win, cx));
        assert!(!cx.has_active_drag());
    });
    strip.release(cx, outside);
    assert_eq!(strip.order(cx, 0), [1]);
    cx.update(|cx| assert_eq!(cx.windows().len(), 1));
}

#[gpui_kit::test]
async fn lost_capture_cannot_detach_a_tab_on_the_next_click(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 1).await;
    let [tab] = strip.tabs(cx, 0, [0]);
    strip.begin(cx, tab.center());
    let outside = point(px(1800.), px(140.));
    strip.drag(cx, outside);
    strip.frame(cx, 0, |win, cx| {
        win.simulate_mouse_move(outside, cx);
        assert!(!cx.has_active_drag());
    });
    strip.release(cx, outside);
    assert_eq!(strip.order(cx, 0), [0]);
    cx.update(|cx| assert_eq!(cx.windows().len(), 1));
}

#[gpui_kit::test]
async fn escape_cancels_an_outside_drag_without_opening_a_window(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 1).await;
    let [tab] = strip.tabs(cx, 0, [0]);
    strip.begin(cx, tab.center());
    let outside = point(px(1800.), px(140.));
    strip.drag(cx, outside);
    strip.frame(cx, 0, |win, cx| win.press("escape", cx));
    strip.release(cx, outside);
    assert_eq!(strip.order(cx, 0), [0]);
    cx.update(|cx| assert_eq!(cx.windows().len(), 1));
}

#[gpui_kit::test]
async fn live_neighbors_slide_and_hold_until_the_pointer_crosses_a_midpoint(
    cx: &mut TestAppContext,
) {
    let strip = Strip::new(cx, 4).await;
    let ids = [0, 1, 2, 3];
    let original = strip.tabs(cx, 0, ids);
    let last = original[3];
    let end = point(last.right() - px(3.), last.center().y);
    strip.begin(cx, original[0].center());
    strip.drag(cx, end);
    let moving = strip.tabs(cx, 32, ids);
    let shifted = strip.tabs(cx, 130, ids);
    for i in 1..4 {
        assert!(
            shifted[i].left() < moving[i].left() && moving[i].left() < original[i].left(),
            "tab {i} should slide from {:?} through {:?} to {:?}",
            original[i],
            moving[i],
            shifted[i]
        );
        assert!((shifted[i].left() - original[i - 1].left()).abs() <= px(1.));
    }
    assert_eq!(strip.order(cx, 0), ids);
    assert_eq!(strip.tabs(cx, 300, ids), shifted);
    strip.drag(cx, original[0].center());
    let returning = strip.tabs(cx, 32, ids);
    assert!(returning[1].left() > shifted[1].left() && returning[1].left() < original[1].left());
    assert_same_slots(strip.tabs(cx, 140, ids), original);

    let mid = original[2].center();
    strip.drag(cx, point(mid.x + px(2.), mid.y));
    let past = strip.tabs(cx, 140, ids);
    assert!(past[2].right() <= past[0].left() && past[0].right() <= past[3].left());
    let before = point(mid.x - px(2.), mid.y);
    strip.drag(cx, before);
    let preview = strip.tabs(cx, 140, ids);
    assert!(preview[1].right() <= preview[0].left() && preview[0].right() <= preview[2].left());
    assert_eq!(strip.order(cx, 0), ids);
    assert_eq!(strip.tabs(cx, 300, ids), preview);
    strip.release(cx, before);
    assert_eq!(strip.order(cx, 0), [1, 0, 2, 3]);
    assert_same_slots(strip.tabs(cx, 0, ids), preview);
}

#[gpui_kit::test]
async fn leaving_the_strip_restores_slots_until_crossing_into_another_pane(
    cx: &mut TestAppContext,
) {
    let strip = Strip::new(cx, 5).await;
    let right = strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.move_tab(4, 0, None, Placement::Right, win, cx);
            let right = w.group(4);
            w.move_tab(3, right, None, Placement::Center, win, cx);
            w.select_tab(0, win, cx);
            right
        })
    });
    cx.run_until_parked();
    let ids = [0, 1, 2, 4, 3];
    let original = strip.tabs(cx, 0, ids);
    let start = original[0].center();
    let end = point(original[2].right() - px(3.), start.y);
    strip.begin(cx, start);
    strip.drag(cx, end);
    let shifted = strip.tabs(cx, 140, ids)[1].left();
    assert!(shifted < original[1].left());
    let own_body = strip.frame(cx, 0, |win, _| win.find(("body", 0usize)).bounds());
    strip.drag(cx, own_body.center());
    let returning = strip.tabs(cx, 32, ids)[1].left();
    assert!(shifted < returning && returning < original[1].left());
    assert_same_slots(strip.tabs(cx, 140, ids), original);
    let body = strip.frame(cx, 0, |win, _| win.find(("body", right)).bounds());
    strip.drag(cx, point(body.right() - px(10.), body.center().y));
    strip.frame(cx, 0, |win, _| assert_dragged_tab_absent(win, 0));
    let [moving] = strip.tabs(cx, 32, [1]);
    let [remaining] = strip.tabs(cx, 140, [1]);
    assert!(remaining.left() < moving.left() && moving.left() < original[1].left());
    strip.frame(cx, 0, |win, cx| {
        assert_dragged_tab_absent(win, 0);
        let pane = win.find(("pane", right)).bounds().scale(win.scale_factor());
        assert!(
            win.painted_quads()
                .iter()
                .any(|q| q.border_color == cx.theme().link
                    && q.bounds.left() == pane.center().x
                    && q.bounds.right() == pane.right())
        );
    });
    assert!((remaining.left() - original[0].left()).abs() <= px(1.));
    assert_eq!(strip.order(cx, 0), [0, 1, 2]);
    strip.drag(cx, end);
    assert!(strip.tabs(cx, 140, ids)[1].left() < original[1].left());
    strip.frame(cx, 0, |win, cx| win.press("escape", cx));
    cx.run_until_parked();
    cx.update(|cx| assert!(!cx.has_active_drag()));
    strip.release(cx, end);
    assert_same_slots(strip.tabs(cx, 140, ids), original);
    assert_eq!(strip.order(cx, 0), [0, 1, 2]);
    assert_eq!(strip.order(cx, right), [4, 3]);

    for width in [TabWidth::Equal, TabWidth::Fixed, TabWidth::Title] {
        strip.frame(cx, 0, |win, cx| {
            strip.workspace.update(cx, |w, cx| {
                w.settings.tab_bar.width = width;
                w.settings.tab_bar.bottom = width == TabWidth::Fixed;
                if w.group(0) == right {
                    w.move_tab(0, 0, Some(1), Placement::Center, win, cx);
                }
                cx.notify();
            });
        });
        cx.run_until_parked();
        let original = strip.tabs(cx, 0, ids);
        let start = original[0].center();
        strip.begin(cx, start);
        // Cross immediately, or leave partway through reordering the source.
        if width != TabWidth::Equal {
            strip.drag(cx, point(original[2].right() - px(3.), start.y));
            strip.tabs(cx, 32, [1]);
        }
        let [last] = strip.tabs(cx, 0, [1]);
        let between = point(original[3].right(), original[3].center().y);
        strip.drag(cx, between);
        strip.frame(cx, 0, |win, _| assert_dragged_tab_absent(win, 0));
        assert_same_slots(strip.tabs(cx, 0, [1]), [last]);
        let [closing, moving] = strip.tabs(cx, 32, [1, 3]);
        let [one, two, before, after] = strip.tabs(cx, 140, [1, 2, 4, 3]);
        let gap = strip.frame(cx, 0, |win, _| {
            assert_dragged_tab_absent(win, 0);
            win.find(("tab-gap", right)).bounds()
        });
        assert!(before.right() <= gap.left() && after.left() >= gap.right());
        assert!(original[4].left() < moving.left() && moving.left() < after.left());
        assert!(one.left() < closing.left() && closing.left() < last.left());
        assert!((one.left() - original[0].left()).abs() <= px(1.));
        assert_eq!(strip.order(cx, 0), [0, 1, 2]);
        assert_eq!(strip.order(cx, right), [4, 3]);
        strip.release(cx, between);
        assert_eq!(strip.order(cx, 0), [1, 2]);
        assert_eq!(strip.order(cx, right), [4, 0, 3]);
        assert_same_slots(strip.tabs(cx, 140, [4, 0, 3]), [before, gap, after]);
        assert_same_slots(strip.tabs(cx, 0, [1, 2]), [one, two]);
        strip.frame(cx, 0, |win, _| {
            assert!(win.find_all(("tab-gap", right)).is_empty())
        });
    }
}

#[gpui_kit::test]
async fn dragging_the_only_tab_hides_its_face_without_closing_the_pane_on_escape(
    cx: &mut TestAppContext,
) {
    let strip = Strip::new(cx, 2).await;
    let right = strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.move_tab(1, 0, None, Placement::Right, win, cx);
            w.group(1)
        })
    });
    cx.run_until_parked();
    let original = strip.tabs(cx, 160, [0, 1]);
    let target = original[0].center();
    let owner = cx.update(|cx| strip.workspace.read(cx).files[&1].pane.entity_id());
    strip.begin(cx, original[1].center());
    strip.drag(cx, target);
    for ms in [0, 160] {
        strip.frame(cx, ms, |win, cx| {
            assert_dragged_tab_absent(win, 1);
            assert!(win.try_find(("pane", right)).is_some());
            assert!(win.try_find(("tab-gap", 0usize)).is_some());
            let w = strip.workspace.read(cx);
            assert_eq!(w.groups[&right].tabs, [1]);
            assert_eq!(w.groups[&0].tabs, [0]);
            assert_eq!(w.files[&1].pane.entity_id(), owner);
        });
    }
    strip.frame(cx, 0, |win, cx| win.press("escape", cx));
    cx.run_until_parked();
    strip.frame(cx, 0, |win, cx| {
        assert!(!cx.has_active_drag());
        assert!(win.try_find(("tab-gap", 0usize)).is_none());
        assert!(win.try_find(("tab", 1usize)).is_some());
    });
    strip.release(cx, target);
    assert_same_slots(strip.tabs(cx, 160, [0, 1]), original);
    assert_eq!(strip.order(cx, right), [1]);
    cx.update(|cx| assert_eq!(strip.workspace.read(cx).files[&1].pane.entity_id(), owner));
}

#[gpui_kit::test]
async fn returning_before_the_next_paint_keeps_the_original_order(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 4).await;
    let right = strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.move_tab(3, 0, None, Placement::Right, win, cx);
            let right = w.group(3);
            w.move_tab(2, right, None, Placement::Center, win, cx);
            w.settings.tab_bar.hide_single = true;
            w.select_tab(1, win, cx);
            right
        })
    });
    cx.run_until_parked();
    let original = strip.tabs(cx, 160, [0, 1, 3, 2]);
    let source = original[1].center();
    strip.begin(cx, source);
    strip.drag(cx, original[2].center());
    strip.frame(cx, 0, |win, _| {
        assert_dragged_tab_absent(win, 1);
        assert!(win.try_find(("tab-hidden", 0usize)).is_some());
        assert!(win.try_find(("tab-gap", right)).is_some());
    });
    // No intermediate mouse-move event in the source strip.
    strip.release(cx, source);
    assert_eq!(strip.order(cx, 0), [0, 1]);
    assert_eq!(strip.order(cx, right), [3, 2]);
    assert_same_slots(strip.tabs(cx, 160, [0, 1, 3, 2]), original);
}

#[gpui_kit::test]
async fn single_tab_fits_title_and_overflow_scrolls_without_changing_focus(
    cx: &mut TestAppContext,
) {
    let strip = Strip::new(cx, 1).await;
    let [single] = strip.tabs(cx, 0, [0]);
    assert!(single.size.width < px(200.));
    strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            for _ in 1..22 {
                w.create_tab(w.active, None, win, cx);
            }
            w.select_tab(0, win, cx);
        });
    });
    strip.frame(cx, 0, |win, cx| {
        assert!(win.find(("tab", 8usize)).visible());
        assert!(win.find(("tab-scroll", 0usize)).visible());
        assert!(win.try_find(("tab", 21usize)).is_none());
        win.scroll(
            ("strip", 0usize),
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-4000.))),
            cx,
        );
    });
    let thumb = strip.frame(cx, 0, |win, cx| {
        assert_eq!(strip.workspace.read(cx).active, 0);
        assert!(win.try_find(("tab", 0usize)).is_none());
        assert!(win.find(("tab", 21usize)).visible());
        let track = win.find(("tab-scroll", 0usize)).bounds();
        point(track.right() - px(20.), track.center().y)
    });
    strip.begin(cx, thumb);
    let shifted = thumb - point(px(200.), px(0.));
    strip.frame(cx, 0, |win, cx| {
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                pressed_button: Some(MouseButton::Left),
                position: shifted,
                ..Default::default()
            }),
            cx,
        );
    });
    strip.release(cx, shifted);
    strip.frame(cx, 0, |win, cx| {
        assert!(win.try_find(("tab", 21usize)).is_none());
        assert_eq!(strip.workspace.read(cx).active, 0);
        win.press("ctrl-tab", cx);
    });
    strip.frame(cx, 0, |win, cx| {
        assert_eq!(strip.workspace.read(cx).active, 1);
        assert!(win.find(("tab", 1usize)).visible());
    });
}

#[gpui_kit::test]
async fn pixel_scroll_keeps_partial_tabs_clickable_and_reorders_the_visible_slot(
    cx: &mut TestAppContext,
) {
    let strip = Strip::new(cx, 22).await;
    let [first, second] = strip.tabs(cx, 150, [0, 1]);
    let delta = second.left() - first.left() + px(25.);
    strip.frame(cx, 0, |win, cx| {
        win.scroll(
            ("strip", 0usize),
            gpui_kit::ScrollDelta::Pixels(point(-delta, px(0.))),
            cx,
        );
    });
    let [partial, target] = strip.tabs(cx, 0, [1, 3]);
    assert!((partial.left() - first.left() + px(25.)).abs() <= px(1.));
    let grab = partial.center();
    strip.begin(cx, grab);
    strip.drag(cx, target.center() - point(px(8.), px(0.)));
    strip.release(cx, target.center() - point(px(8.), px(0.)));
    assert_eq!(&strip.order(cx, 0)[..4], &[0, 2, 1, 3]);
    strip.frame(cx, 150, |win, cx| {
        win.scroll(
            ("strip", 0usize),
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(4000.))),
            cx,
        );
    });
    strip.frame(cx, 0, |win, cx| {
        win.scroll(
            ("strip", 0usize),
            gpui_kit::ScrollDelta::Pixels(point(px(0.), -delta)),
            cx,
        );
    });
    strip.frame(cx, 0, |win, cx| {
        win.click(("tab", 2usize), cx);
        assert_eq!(strip.workspace.read(cx).active, 2);
    });
}

#[gpui_kit::test]
async fn scrollbar_appears_over_tabs_and_expands_on_thumb_hover(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 22).await;
    let thickness = |win: &Window| {
        let track = win
            .find(("tab-scroll", 0usize))
            .bounds()
            .scale(win.scale_factor());
        win.painted_quads()
            .iter()
            .filter(|q| {
                track.contains(&q.bounds.center())
                    && q.bounds.size.width > track.size.width * 0.2
                    && q.bounds.size.width < track.size.width
                    && q.bounds.size.height <= track.size.height
                    && q.background.as_solid().is_some_and(|c| c.a > 0.)
            })
            .map(|q| q.bounds.size.height.as_f32())
            .fold(0., f32::max)
    };
    strip.frame(cx, 0, |win, cx| {
        cx.set_reduce_motion(true);
        // GPUI measures scrollbar idle time on the system clock.
        let theme = gpui_kit::base::Theme::global_mut(cx);
        let motion = theme.scrollbar.motion().with_idle(Duration::ZERO);
        theme.scrollbar = theme.scrollbar.clone().with_motion(motion);
        win.simulate_mouse_move(win.find(("body", 0usize)).bounds().center(), cx);
    });
    strip.frame(cx, 0, |win, cx| {
        assert_eq!(thickness(win), 0.);
        win.simulate_mouse_move(win.find(("tab", 0usize)).bounds().center(), cx);
    });
    let thin = strip.frame(cx, 200, |win, cx| {
        let track = win.find(("tab-scroll", 0usize)).bounds();
        let thin = thickness(win);
        assert!(thin > 0.);
        win.simulate_mouse_move(point(track.left() + px(42.), track.center().y), cx);
        thin
    });
    strip.frame(cx, 200, |win, cx| {
        assert!(thickness(win) > thin);
        win.simulate_mouse_move(win.find(("body", 0usize)).bounds().center(), cx);
    });
    strip.frame(cx, 0, |win, _| assert_eq!(thickness(win), 0.));
}

#[gpui_kit::test]
async fn overflow_tracks_live_divider_without_taking_body_height(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 5).await;
    let right = strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.move_tab(4, 0, None, Placement::Right, win, cx);
            w.group(4)
        })
    });
    for bottom in [false, true] {
        strip.workspace.update(cx, |w, cx| {
            w.settings.tab_bar.bottom = bottom;
            cx.notify();
        });
        let (seam, body) = strip.frame(cx, 100, |win, _| {
            let body = win.find(("body", 0usize)).bounds();
            let x = win.find(("split-second", right)).bounds().left();
            assert!(win.try_find(("tab-scroll", 0usize)).is_none());
            (point(x, body.center().y), body)
        });
        strip.begin(cx, seam);
        strip.drag(cx, seam - point(px(18.), px(0.)));
        strip.drag(cx, point(body.left() + px(295.), seam.y));
        strip.frame(cx, 0, |win, cx| {
            assert!(cx.has_active_drag());
            let header = win.find(("strip", 0usize)).bounds();
            let overlay = win.find(("tab-scroll", 0usize)).bounds();
            assert!(overlay.top() >= header.top() && overlay.bottom() <= header.bottom());
            assert_eq!(overlay.size.width, header.size.width);
            assert_eq!(
                body.size.height,
                win.find(("body", 0usize)).bounds().size.height
            );
            assert!(win.try_find(("tab-scroll", right)).is_none());
        });
        strip.drag(cx, seam);
        strip.frame(cx, 0, |win, cx| {
            assert!(cx.has_active_drag());
            assert!(win.try_find(("tab-scroll", 0usize)).is_none());
        });
        strip.release(cx, seam);
    }
}

#[gpui_kit::test]
async fn dragging_marked_tabs_moves_the_range_in_strip_order(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 6).await;
    let right = strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.move_tab(5, 0, None, Placement::Right, win, cx);
            w.select_tab(0, win, cx);
            w.group(5)
        })
    });
    strip.frame(cx, 150, |win, cx| {
        win.click_with_modifiers(
            ("tab", 3usize),
            gpui_kit::Modifiers {
                shift: true,
                ..Default::default()
            },
            cx,
        );
        win.click_with_modifiers(
            ("tab", 1usize),
            gpui_kit::Modifiers {
                control: true,
                ..Default::default()
            },
            cx,
        );
        assert_eq!(strip.workspace.read(cx).groups[&0].marked, [0, 2, 3].into());
    });
    let [grab, target] = strip.tabs(cx, 150, [2, 5]);
    let end = point(target.left() + px(3.), target.center().y);
    strip.begin(cx, grab.center());
    strip.drag(cx, end);
    let preview = strip.frame(cx, 150, |win, _| {
        [0usize, 2, 3].map(|id| {
            assert_dragged_tab_absent(win, id);
            win.find(("tab-batch-gap", id)).bounds()
        })
    });
    assert!(preview.windows(2).all(|p| p[0].right() <= p[1].left()));
    strip.release(cx, end);
    assert_eq!(strip.order(cx, 0), [1, 4]);
    assert_eq!(strip.order(cx, right), [0, 2, 3, 5]);
    assert_same_slots(strip.tabs(cx, 150, [0, 2, 3]), preview);
    strip.frame(cx, 0, |win, cx| {
        assert_eq!(
            strip.workspace.read(cx).groups[&right].marked,
            [0, 2, 3].into()
        );
        win.click(("tab", 5usize), cx);
        win.render_frame(cx);
        assert!(win.try_find(("clear-tab-selection", right)).is_none());
        let w = strip.workspace.read(cx);
        assert!(w.groups[&right].marked.is_empty());
        assert_eq!(w.groups[&right].anchor, None);
        assert_eq!(w.active, 5);
    });
}

#[gpui_kit::test]
async fn plain_click_clears_marks_and_starts_the_next_range_at_the_clicked_tab(
    cx: &mut TestAppContext,
) {
    let strip = Strip::new(cx, 5).await;
    let shift = gpui_kit::Modifiers {
        shift: true,
        ..Default::default()
    };
    strip.frame(cx, 150, |win, cx| {
        win.click_with_modifiers(("tab", 3usize), shift, cx);
        win.render_frame(cx);
        assert_eq!(
            strip.workspace.read(cx).groups[&0].marked,
            [0, 1, 2, 3].into()
        );
        win.click(("tab", 2usize), cx);
        win.render_frame(cx);
        let w = strip.workspace.read(cx);
        assert_eq!(w.active, 2);
        assert!(w.groups[&0].marked.is_empty());
        assert_eq!(w.groups[&0].anchor, None);

        win.click_with_modifiers(("tab", 4usize), shift, cx);
        win.render_frame(cx);
        assert_eq!(strip.workspace.read(cx).groups[&0].marked, [2, 3, 4].into());
        assert!(win.try_find(("clear-tab-selection", 0usize)).is_none());
        win.right_click(("tab", 3usize), cx);
    });
    cx.run_until_parked();
    strip.frame(cx, 150, |win, cx| {
        let mut menu = win.within("popup-menu");
        let item = menu.find_by_label(&itinavis::label("tabs.clear_selection"));
        menu.click(item.path().last().unwrap().clone(), cx);
        let w = strip.workspace.read(cx);
        assert!(w.groups[&0].marked.is_empty());
        assert_eq!(w.active, 2);
    });
}

#[gpui_kit::test]
async fn leaving_a_tab_selection_clears_marks_but_keeps_each_active_tab(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 4).await;
    let right = strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.move_tab(3, 0, None, Placement::Right, win, cx);
            let right = w.group(3);
            w.move_tab(2, right, None, Placement::Center, win, cx);
            w.select_tab(0, win, cx);
            right
        })
    });
    for action in ["body", "other", "key", "switch", "extend"] {
        strip.frame(cx, 150, |win, cx| {
            win.click(("tab", 0usize), cx);
            win.click_with_modifiers(("tab", 1usize), gpui_kit::Modifiers::shift(), cx);
            win.render_frame(cx);
            assert_eq!(strip.workspace.read(cx).groups[&0].marked, [0, 1].into());
            match action {
                "body" => win.click(("body", 0usize), cx),
                "other" => win.click(("tab", 2usize), cx),
                "key" => win.press("down", cx),
                "switch" => win.press("tab", cx),
                _ => win.click_with_modifiers(("tab", 3usize), gpui_kit::Modifiers::shift(), cx),
            }
            win.render_frame(cx);
            let w = strip.workspace.read(cx);
            assert!(w.groups[&0].marked.is_empty(), "{action}");
            assert_eq!(w.groups[&0].anchor, None);
            assert_eq!(w.groups[&0].active, 0);
            assert_eq!(w.groups[&right].active, 2);
            assert_eq!(
                w.groups[&right].marked.len(),
                if action == "extend" { 2 } else { 0 }
            );
        });
    }
}

#[gpui_kit::test]
async fn keyboard_and_tab_list_navigation_also_reset_the_selection(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 4).await;
    for (use_list, expected) in [(false, 1), (true, 3)] {
        strip.frame(cx, 150, |win, cx| {
            win.click_with_modifiers(
                ("tab", 2usize),
                gpui_kit::Modifiers {
                    control: true,
                    ..Default::default()
                },
                cx,
            );
            win.render_frame(cx);
            assert_eq!(strip.workspace.read(cx).groups[&0].marked.len(), 2);
            if use_list {
                win.right_click(("tab-add", 0usize), cx);
            } else {
                win.press("ctrl-tab", cx);
            }
        });
        cx.run_until_parked();
        if use_list {
            strip.frame(cx, 150, |win, cx| {
                let mut menu = win.within("popup-menu");
                let action = menu.find_by_label("Work");
                menu.click(action.path().last().unwrap().clone(), cx);
            });
            cx.run_until_parked();
        }
        cx.update(|cx| {
            let w = strip.workspace.read(cx);
            assert_eq!(w.active, expected);
            assert!(w.groups[&0].marked.is_empty());
            assert_eq!(w.groups[&0].anchor, None);
        });
    }
}

#[gpui_kit::test]
async fn disjoint_selection_previews_as_one_block_before_commit_or_escape(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 6).await;
    strip.frame(cx, 0, |_, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.groups.get_mut(&0).unwrap().set_marks(&[0, 2, 3], 2);
            cx.notify();
        });
    });
    for cancel in [true, false] {
        let [grab, last] = strip.tabs(cx, 150, [2, 5]);
        let end = point(last.right() - px(2.), last.center().y);
        strip.begin(cx, grab.center());
        strip.drag(cx, end);
        let preview = strip.tabs(cx, 150, [1, 4, 5, 0, 2, 3]);
        assert!(preview.windows(2).all(|p| p[0].right() <= p[1].left()));
        assert_eq!(strip.order(cx, 0), [0, 1, 2, 3, 4, 5]);
        if cancel {
            strip.frame(cx, 0, |win, cx| win.press("escape", cx));
            strip.release(cx, end);
            assert_eq!(strip.order(cx, 0), [0, 1, 2, 3, 4, 5]);
        } else {
            strip.release(cx, end);
            assert_eq!(strip.order(cx, 0), [1, 4, 5, 0, 2, 3]);
            assert_same_slots(strip.tabs(cx, 150, [1, 4, 5, 0, 2, 3]), preview);
        }
        cx.update(|cx| assert_eq!(strip.workspace.read(cx).groups[&0].marked, [0, 2, 3].into()));
    }
}

#[gpui_kit::test]
async fn double_click_renames_a_tab_and_respects_the_configured_action(cx: &mut TestAppContext) {
    use crate::settings::{DoubleClick, TabBar};
    let strip = Strip::new(cx, 2).await;
    assert_eq!(TabBar::default().double_click, DoubleClick::Rename);
    assert_eq!(
        serde_json::from_str::<TabBar>(r#"{"double_click":"none"}"#)
            .unwrap()
            .double_click,
        DoubleClick::Rename
    );
    strip.frame(cx, 150, |win, cx| win.double_click(("tab", 1usize), cx));
    strip.frame(cx, 150, |win, cx| {
        win.click("tab-name", cx);
        win.press(
            if cx.platform_info().is_mac() {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        win.input("Renamed", cx);
        win.click("ok", cx);
    });
    strip.frame(cx, 150, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            assert_eq!(w.display_name(1, cx), "Renamed");
            w.settings.tab_bar.double_click = DoubleClick::None;
            cx.notify();
        });
        win.double_click(("tab", 0usize), cx);
    });
    strip.frame(cx, 150, |win, cx| {
        assert!(!win.has_active_dialog(cx));
        assert_eq!(strip.workspace.read(cx).active, 0);
    });
}

#[gpui_kit::test]
async fn context_actions_keep_the_same_selection_after_gather_split_and_merge(
    cx: &mut TestAppContext,
) {
    let strip = Strip::new(cx, 5).await;
    strip.frame(cx, 150, |win, cx| {
        win.click_with_modifiers(
            ("tab", 2usize),
            gpui_kit::Modifiers {
                control: true,
                ..Default::default()
            },
            cx,
        );
    });
    let menu_action = |cx: &mut TestAppContext, key, with_count| {
        strip.frame(cx, 150, |win, cx| win.right_click(("tab", 2usize), cx));
        cx.run_until_parked();
        strip.frame(cx, 150, |win, cx| {
            let mut menu = win.within("popup-menu");
            let mut title = itinavis::label(key);
            if with_count {
                title.push_str(" · 2");
            }
            let action = menu.find_by_label(&title);
            menu.click(action.path().last().unwrap().clone(), cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let w = strip.workspace.read(cx);
            let group = w.group(2);
            assert_eq!(w.groups[&group].moving(2), [0, 2]);
            group
        })
    };
    assert_eq!(menu_action(cx, "tabs.gather", false), 0);
    assert_eq!(strip.order(cx, 0), [1, 0, 2, 3, 4]);
    menu_action(cx, "tabs.pin_selected", true);
    cx.update(|cx| {
        let w = strip.workspace.read(cx);
        assert!(w.files[&0].pinned && w.files[&2].pinned && !w.files[&1].pinned);
    });
    menu_action(cx, "tabs.unpin_selected", true);
    let right = menu_action(cx, "tabs.split_selected", false);
    assert_eq!(strip.order(cx, right), [0, 2]);
    assert_eq!(strip.order(cx, 0), [1, 3, 4]);
    assert_eq!(menu_action(cx, "tabs.transfer_selected", true), 0);
    assert_eq!(strip.order(cx, 0), [1, 3, 4, 0, 2]);
    menu_action(cx, "tabs.close_others", false);
    strip.frame(cx, 150, |win, cx| win.click("ok", cx));
    cx.run_until_parked();
    assert_eq!(strip.order(cx, 0), [0, 2]);
}

#[gpui_kit::test]
async fn select_all_includes_hidden_tabs_and_cancel_keeps_them_selected(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 18).await;
    strip.frame(cx, 150, |win, cx| {
        assert!(win.try_find(("tab", 17usize)).is_none());
        win.right_click(("tab", 1usize), cx);
    });
    cx.run_until_parked();
    strip.frame(cx, 150, |win, cx| {
        let mut menu = win.within("popup-menu");
        let action = menu.find_by_label(&itinavis::label("tabs.select_all"));
        menu.click(action.path().last().unwrap().clone(), cx);
    });
    cx.run_until_parked();
    for action in ["cancel", "ok"] {
        strip.frame(cx, 150, |win, cx| {
            assert_eq!(strip.workspace.read(cx).groups[&0].marked.len(), 18);
            win.click(("tab-close", 1usize), cx);
        });
        cx.run_until_parked();
        strip.frame(cx, 150, |win, cx| win.click(action, cx));
        cx.run_until_parked();
    }
    cx.update(|cx| {
        let w = strip.workspace.read(cx);
        assert!(w.groups.is_empty() && w.files.is_empty());
    });
}

#[gpui_kit::test]
async fn grip_closes_the_clicked_pane_including_unmarked_tabs(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 4).await;
    strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.move_tab(3, 0, None, Placement::Right, win, cx);
            w.groups.get_mut(&0).unwrap().set_marks(&[0, 1], 0);
            w.files.get_mut(&2).unwrap().pinned = true;
        });
    });
    let close = |cx: &mut TestAppContext, group: usize| {
        cx.run_until_parked();
        strip.frame(cx, 150, |win, cx| win.right_click(("grip", group), cx));
        cx.run_until_parked();
        strip.frame(cx, 150, |win, cx| {
            let mut menu = win.within("popup-menu");
            let action = menu.find_by_label(&itinavis::label("pane.close"));
            menu.click(action.path().last().unwrap().clone(), cx);
        });
        cx.run_until_parked();
    };
    close(cx, 0);
    strip.frame(cx, 150, |win, cx| {
        assert!(!win.has_active_dialog(cx));
        strip.workspace.update(cx, |w, cx| {
            assert_eq!(w.active, 3);
            assert_eq!(w.notice, Some(itinavis::label("pane.unpin_first")));
            w.files.get_mut(&2).unwrap().pinned = false;
            cx.notify();
        });
    });
    for action in ["cancel", "ok"] {
        close(cx, 0);
        strip.frame(cx, 150, |win, cx| {
            assert!(win.has_active_dialog(cx));
            let w = strip.workspace.read(cx);
            assert_eq!(w.groups[&0].tabs, [0, 1, 2]);
            assert_eq!(w.active, 3);
            win.click(action, cx);
        });
        cx.run_until_parked();
    }
    let remaining = cx.update(|cx| strip.workspace.read(cx).group(3));
    assert_eq!(strip.order(cx, remaining), [3]);
    close(cx, remaining);
    strip.frame(cx, 150, |win, cx| {
        assert!(strip.workspace.read(cx).files.is_empty());
        assert!(win.find("empty-window").visible());
    });
}

#[gpui_kit::test]
async fn selected_tabs_close_together_by_cross_middle_button_or_menu(cx: &mut TestAppContext) {
    for method in ["cross", "middle", "menu", "shortcut"] {
        let strip = Strip::new(cx, 5).await;
        strip.frame(cx, 0, |win, cx| {
            strip.workspace.update(cx, |w, cx| {
                w.files.get_mut(&2).unwrap().pinned = true;
                w.settings.legacy_pane_keys = false;
                w.groups.get_mut(&0).unwrap().set_marks(&[0, 1, 2], 0);
                cx.notify();
            });
            win.render_frame(cx);
            assert!(win.try_find(("tab", 2usize)).is_some());
            assert!(win.try_find(("tab-close", 2usize)).is_none());
            assert!(win.try_find(("tab-close", 1usize)).is_some());
            win.click(("tab-close", 4usize), cx);
            assert!(!win.has_active_dialog(cx));
        });
        assert_eq!(strip.order(cx, 0), [0, 1, 2, 3]);
        strip.frame(cx, 150, |win, cx| match method {
            "cross" => win.click(("tab-close", 1usize), cx),
            "shortcut" => win.press("ctrl-w", cx),
            "middle" => {
                let position = win.find(("tab", 1usize)).bounds().center();
                win.simulate_mouse_move(position, cx);
                win.render_frame(cx);
                win.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        button: MouseButton::Middle,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                win.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        button: MouseButton::Middle,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
            }
            _ => win.right_click(("tab", 1usize), cx),
        });
        cx.run_until_parked();
        if method == "menu" {
            strip.frame(cx, 150, |win, cx| {
                let mut menu = win.within("popup-menu");
                let action =
                    menu.find_by_label(&format!("{} · 2", itinavis::label("tabs.close_selected")));
                menu.click(action.path().last().unwrap().clone(), cx);
            });
            cx.run_until_parked();
        }
        assert_eq!(strip.order(cx, 0), [0, 1, 2, 3]);
        strip.frame(cx, 150, |win, cx| {
            assert!(win.has_active_dialog(cx), "{method}");
            win.click("ok", cx);
        });
        cx.run_until_parked();
        assert_eq!(strip.order(cx, 0), [2, 3], "{method}");
        strip.frame(cx, 150, |win, cx| {
            assert!(!win.has_active_dialog(cx));
            assert_eq!(strip.workspace.read(cx).groups[&0].marked, [2].into());
        });
    }
}

#[gpui_kit::test]
async fn receiving_strip_retargets_while_sliding_and_closes_on_leave(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 4).await;
    // The fourth tab should require compressing its neighbours.
    cx.simulate_window_resize(strip.window, size(px(800.), px(700.)));
    strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.settings.tab_bar.width = TabWidth::Equal;
            w.move_tab(3, 0, None, Placement::Below, win, cx);
        })
    });
    cx.run_until_parked();
    let ids = [0, 1, 2];
    let [a, b, c, source] = strip.tabs(cx, 150, [0, 1, 2, 3]);
    let first = point(a.left() + px(3.), a.center().y);
    let last = point(c.right() - px(3.), c.center().y);
    strip.begin(cx, source.center());
    strip.drag(cx, point(source.left() + px(12.), source.center().y));
    for pos in [first, last].into_iter().cycle().take(8) {
        strip.drag(cx, pos);
        let slots = strip.tabs(cx, 0, ids);
        assert!(slots.iter().all(|slot| slot.size.width > px(100.)));
    }
    strip.drag(cx, first);
    let opening = strip.tabs(cx, 28, ids);
    assert!(opening[0].left() > a.left());

    strip.drag(cx, last);
    let reversing = strip.tabs(cx, 30, ids);
    let end = strip.tabs(cx, 130, ids);
    assert!(end[0].left() < reversing[0].left() && reversing[0].left() < opening[0].left());
    assert!(end[1].left() < reversing[1].left() && reversing[1].left() < opening[1].left());
    let outside = point(first.x, first.y + px(90.));
    strip.drag(cx, outside);
    let closing = strip.tabs(cx, 30, ids);
    assert!(end[1].left() < closing[1].left() && closing[1].left() < b.left());
    assert_same_slots(strip.tabs(cx, 130, ids), [a, b, c]);
    strip.frame(cx, 0, |win, _| {
        assert!(win.try_find(("tab-gap", 0usize)).is_none())
    });

    // The pointer is over the original middle boundary. Releasing during
    // animation must keep that insertion index, regardless of drawn widths.
    let middle = point(b.right(), b.center().y);
    strip.drag(cx, middle);
    strip.tabs(cx, 20, ids);
    strip.release(cx, middle);
    assert_eq!(strip.order(cx, 0), [0, 1, 3, 2]);
}

#[gpui_kit::test]
async fn reduced_motion_reorders_overflow_without_moving_hidden_tabs(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 12).await;
    cx.update(|cx| cx.set_reduce_motion(true));
    cx.simulate_window_resize(strip.window, size(px(840.), px(650.)));
    cx.run_until_parked();
    for width in [TabWidth::Equal, TabWidth::Fixed, TabWidth::Title] {
        let mut order = strip.order(cx, 0);
        let first = order[0];
        strip.frame(cx, 0, |win, cx| {
            strip.workspace.update(cx, |w, cx| {
                w.settings.tab_bar.width = width;
                w.select_tab(first, win, cx);
            });
        });
        let visible = strip.frame(cx, 0, |win, _| {
            order
                .iter()
                // Drag to the last fully visible face. A partial trailing
                // tab can extend past the controls and even the window.
                .take_while(|&&id| {
                    win.try_find(("tab", id)).is_some_and(|tab| {
                        tab.bounds().right()
                            <= win.find(("tab-content", 0usize)).bounds().right() + px(1.)
                    })
                })
                .count()
        });
        assert!((3..order.len()).contains(&visible));
        let ids = [first, order[1], order[visible - 1]];
        let [source, second, last] = strip.tabs(cx, 0, ids);
        let end = point(last.right() - px(3.), last.center().y);
        strip.begin(cx, source.center());
        strip.drag(cx, end);
        let preview = strip.tabs(cx, 0, ids);
        assert!(preview[1].left() < second.left() && preview[2].right() <= preview[0].left());
        assert_eq!(strip.tabs(cx, 200, ids), preview);
        assert_eq!(strip.order(cx, 0), order);
        strip.release(cx, end);
        order[..visible].rotate_left(1);
        assert_eq!(strip.order(cx, 0), order);
        assert_same_slots(strip.tabs(cx, 0, ids), preview);

        let beginning = point(source.left() + px(3.), source.center().y);
        strip.begin(cx, preview[0].center());
        strip.drag(cx, beginning);
        assert_same_slots(strip.tabs(cx, 0, ids), [source, second, last]);
        strip.release(cx, beginning);
        order[..visible].rotate_right(1);
        assert_eq!(strip.order(cx, 0), order);
        assert_same_slots(strip.tabs(cx, 0, ids), [source, second, last]);
    }
}

// The receiving strip must lay out a real tab. The old insertion cue was a
// two-pixel vertical line spanning the grip, painted over the floating title.
fn assert_no_insertion_marker(win: &Window, cx: &App) {
    let scale = win.scale_factor();
    let height = win.find(("grip", 0usize)).bounds().scale(scale).size.height;
    assert!(
        !win.painted_quads().iter().any(|q| {
            q.background.as_solid() == Some(cx.theme().link)
                && q.bounds.size.width.as_f32() <= 2. * scale + 1.
                && (q.bounds.size.height - height).as_f32().abs() <= 1.
        }),
        "unexpected vertical insertion marker"
    );
}

fn assert_focused_surface(win: &Window, cx: &App, right: usize, face: Bounds<Pixels>) {
    let scale = win.scale_factor();
    let face = face.scale(scale);
    let strips = [0, right].map(|group| win.find(("strip", group)).bounds().scale(scale));
    let quads = win.painted_quads();
    let indicators: Vec<_> = quads
        .iter()
        .filter(|q| {
            q.background.as_solid() == Some(cx.theme().primary)
                && q.content_mask.bounds.contains(&q.bounds.center())
                && q.bounds.size.width.as_f32() > 10. * scale
                && q.bounds.size.height.as_f32() == 2. * scale
                && strips.iter().any(|s| s.contains(&q.bounds.center()))
        })
        .map(|q| q.bounds)
        .collect();
    assert_eq!(
        indicators.len(),
        1,
        "focus indicators in both strips: {indicators:?}"
    );
    let indicator = indicators[0];
    assert!(face.contains(&indicator.center()));
    assert!(indicator.left() > face.left() && indicator.right() < face.right());

    // The texture has an opaque workspace-colored base. A recessed frame
    // during the handoff would either omit that base or tint it with a veil.
    let fills: Vec<_> = quads
        .iter()
        .filter(|q| q.bounds == face && q.content_mask.bounds.contains(&face.center()))
        .filter_map(|q| q.background.as_solid())
        .filter(|fill| fill.a > 0.)
        .collect();
    assert_eq!(
        fills,
        [cx.theme().background],
        "whole focused face {face:?}"
    );
}

#[gpui_kit::test]
async fn right_to_left_drag_previews_both_ends_of_unequal_strips_and_cancels_cleanly(
    cx: &mut TestAppContext,
) {
    for (width, fraction) in [
        (TabWidth::Equal, 0.6),
        (TabWidth::Title, 0.4),
        (TabWidth::Fixed, 0.6),
    ] {
        let strip = Strip::new(cx, 5).await;
        cx.simulate_window_resize(strip.window, size(px(2100.), px(750.)));
        let right = strip.frame(cx, 0, |win, cx| {
            strip.workspace.update(cx, |w, cx| {
                w.settings.tab_bar.width = width;
                w.settings.tab_bar.bottom = width == TabWidth::Title;
                w.move_tab(4, 0, None, Placement::Right, win, cx);
                let right = w.group(4);
                w.move_tab(3, right, None, Placement::Center, win, cx);
                w.ratios.insert(right, fraction);
                w.select_tab(0, win, cx);
                w.select_tab(3, win, cx);
                right
            })
        });
        cx.run_until_parked();
        let pane = strip.frame(cx, 150, |win, cx| {
            let a = win.find(("strip", 0usize)).bounds();
            let b = win.find(("strip", right)).bounds();
            assert!(a.right() <= b.left());
            assert!(
                (a.size.width - b.size.width).abs() > px(100.),
                "{a:?} {b:?}"
            );
            assert_eq!(a.size.width > b.size.width, fraction > 0.5);
            strip.workspace.read(cx).files[&3].pane.entity_id()
        });
        for (first, cancel) in [(true, true), (false, true), (true, false), (false, false)] {
            // Drag Work while selected to the front, and while its neighbour
            // is selected to the end. Cancellation must retain that neighbour.
            let source_active = if first { 3 } else { 4 };
            strip.frame(cx, 0, |win, cx| {
                strip.workspace.update(cx, |w, cx| {
                    if w.group(3) != right {
                        w.move_tab(3, right, None, Placement::Center, win, cx);
                    }
                    w.select_tab(0, win, cx);
                    w.select_tab(source_active, win, cx);
                });
                win.render_frame(cx);
            });
            cx.run_until_parked();
            let original = strip.tabs(cx, 150, [0, 1, 2, 4, 3]);
            if !first {
                assert!(original[4].size.height < original[3].size.height);
            }
            let source = original[4].center();
            let target = if first {
                point(original[0].left() + px(3.), original[0].center().y)
            } else {
                point(original[2].right() - px(3.), original[2].center().y)
            };
            strip.begin(cx, source);
            strip.drag(cx, point(source.x - px(12.), source.y));
            strip.drag(cx, target);
            let preview = |cx: &mut TestAppContext, ms| {
                strip.frame(cx, ms, |win, cx| {
                    assert_no_insertion_marker(win, cx);
                    assert_dragged_tab_absent(win, 3);
                    assert!(win.try_find(("tab-gap", right)).is_none());
                    let gap = win.find(("tab-gap", 0usize));
                    assert_eq!(gap.label(), Some("Work"));
                    let [a, b, c] = [0usize, 1, 2].map(|id| win.find(("tab", id)).bounds());
                    let gap = gap.bounds();
                    assert_eq!(strip.workspace.read(cx).active, source_active);
                    assert_focused_surface(win, cx, right, gap);
                    let slots = if first {
                        [gap, a, b, c]
                    } else {
                        [a, b, c, gap]
                    };
                    let left = win.find(("strip", 0usize)).bounds();
                    assert!(left.contains(&gap.center()));
                    assert!(gap.size.width > px(0.) && gap.size.height > px(0.));
                    assert!(slots.windows(2).all(|s| s[0].right() < s[1].left()));
                    slots
                })
            };
            let start = preview(cx, 0);
            let moving = preview(cx, 35);
            let slots = preview(cx, 125);
            let index = if first { 0 } else { 3 };
            assert!(start[index].size.width < moving[index].size.width);
            assert!(moving[index].size.width < slots[index].size.width);
            if first {
                assert!(
                    original[0].left() < moving[1].left() && moving[1].left() < slots[1].left()
                );
            }
            assert_same_slots(preview(cx, 200), slots);
            assert_eq!(strip.order(cx, 0), [0, 1, 2]);
            assert_eq!(strip.order(cx, right), [4, 3]);
            if cancel {
                strip.frame(cx, 0, |win, cx| win.press("escape", cx));
                cx.run_until_parked();
                strip.frame(cx, 0, |win, cx| {
                    assert!(!cx.has_active_drag());
                    assert!(win.try_find(("tab-gap", 0usize)).is_none());
                    assert!(win.try_find(("tab", 3usize)).is_some());
                    assert_no_insertion_marker(win, cx);
                });
            }
            // Mouse-up after Escape must not commit the stale destination.
            let moved = index;
            strip.release_and_check(cx, target, |win, cx| {
                // Inspect the very first paint, before advancing the executor
                // or allowing a fresh lift animation to mask a one-frame dip.
                win.render_frame(cx);
                assert_no_insertion_marker(win, cx);
                let active = if cancel { source_active } else { 3 };
                let face = win.find(("tab", active)).bounds();
                assert_focused_surface(win, cx, right, face);
                if !cancel {
                    assert_same_slots([face], [slots[moved]]);
                    assert_eq!(face.top(), slots[moved].top());
                    assert_eq!(face.bottom(), slots[moved].bottom());
                }
            });
            if cancel {
                assert_eq!(strip.order(cx, 0), [0, 1, 2]);
                assert_eq!(strip.order(cx, right), [4, 3]);
                assert_same_slots(strip.tabs(cx, 160, [0, 1, 2, 4, 3]), original);
            } else {
                let expected = if first { [3, 0, 1, 2] } else { [0, 1, 2, 3] };
                assert_eq!(strip.order(cx, 0), expected);
                assert_eq!(strip.order(cx, right), [4]);
                assert_same_slots(strip.tabs(cx, 0, expected), slots);
                let settled = strip.tabs(cx, 160, expected);
                assert_same_slots(settled, slots);
                assert_eq!(settled[moved].top(), slots[moved].top());
                assert_eq!(settled[moved].bottom(), slots[moved].bottom());
            }
            strip.frame(cx, 0, |win, cx| {
                let w = strip.workspace.read(cx);
                let group = if cancel { right } else { 0 };
                let active = if cancel { source_active } else { 3 };
                assert_eq!(w.active, active);
                assert_eq!(w.groups[&group].active, active);
                assert_eq!(w.group(3), group);
                assert_eq!(w.files[&3].pane.entity_id(), pane);
                assert!(w.focus.is_focused(win));
                assert!(win.try_find("tab-drag-title").is_none());
                for id in [0, right] {
                    assert!(win.try_find(("tab-gap", id)).is_none());
                }
                assert_no_insertion_marker(win, cx);
                assert_focused_surface(win, cx, right, win.find(("tab", active)).bounds());
            });
        }
    }
}

#[gpui_kit::test]
async fn lift_survives_drag_between_panes_and_switches_across_overflow_pages(
    cx: &mut TestAppContext,
) {
    let strip = Strip::new(cx, 4).await;
    let right = strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.settings.tab_bar.width = TabWidth::Fixed;
            w.move_tab(3, 0, None, Placement::Right, win, cx);
            let right = w.group(3);
            w.move_tab(2, right, None, Placement::Center, win, cx);
            w.select_tab(0, win, cx);
            right
        })
    });
    cx.run_until_parked();
    let [source, target] = strip.tabs(cx, 160, [0, 3]);
    let before = point(target.left() + px(3.), target.center().y);
    strip.begin(cx, source.center());
    strip.drag(cx, before);
    strip.release(cx, before);
    assert_eq!(strip.order(cx, right), [0, 3, 2]);

    let heights = |cx: &mut TestAppContext, ms| strip.tabs(cx, ms, [0, 3]).map(|b| b.size.height);
    let [raised, rest] = heights(cx, 160);
    assert!(raised > rest);
    for (from, to) in [(0, 1), (1, 0)] {
        strip.frame(cx, 0, |win, cx| win.click(("tab", [0usize, 3][to]), cx));
        let start = heights(cx, 0);
        let middle = heights(cx, 42);
        let end = heights(cx, 120);
        assert_eq!([start[from], start[to]], [raised, rest]);
        assert_eq!([end[from], end[to]], [rest, raised]);
        assert!(middle.iter().all(|&h| rest < h && h < raised), "{middle:?}");
    }

    // At one tab per page none of the next page's faces survived the
    // previous render. Activation must still lift the incoming face.
    cx.simulate_window_resize(strip.window, size(px(520.), px(600.)));
    cx.run_until_parked();
    for next in [3usize, 2, 0] {
        strip.frame(cx, 0, |win, cx| {
            assert!(win.try_find(("tab", next)).is_none());
            win.press("ctrl-tab", cx);
            assert_eq!(strip.workspace.read(cx).active, next);
        });
        let height = |cx: &mut TestAppContext, ms| strip.tabs(cx, ms, [next])[0].size.height;
        assert_eq!(height(cx, 0), rest);
        let moving = height(cx, 42);
        assert!(
            rest < moving && moving < raised,
            "tab {next} snapped to {moving:?}"
        );
        assert_eq!(height(cx, 120), raised);
    }
}
