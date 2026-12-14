use super::*;
use crate::settings::TabWidth;
use gpui_kit::{
    AnyWindowHandle, Bounds, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, PlatformInput, Point, component::ActiveTheme, point, size,
};
use std::time::Duration;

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
        });
        cx.run_until_parked();
        cx.update(|cx| assert!(!cx.has_active_drag()));
    }

    fn order(&self, cx: &mut TestAppContext, group: usize) -> Vec<usize> {
        cx.update(|cx| self.workspace.read(cx).groups[&group].tabs.clone())
    }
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
async fn leaving_the_strip_escape_and_cross_group_drop_restore_source_slots(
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
    let body = strip.frame(cx, 0, |win, _| win.find(("body", right)).bounds());
    strip.drag(cx, point(body.right() - px(10.), body.center().y));
    let returning = strip.tabs(cx, 32, ids)[1].left();
    assert!(shifted < returning && returning < original[1].left());
    assert_same_slots(strip.tabs(cx, 140, ids), original);
    strip.frame(cx, 0, |win, cx| {
        let pane = win.find(("pane", right)).bounds().scale(win.scale_factor());
        assert!(
            win.painted_quads()
                .iter()
                .any(|q| q.border_color == cx.theme().link
                    && q.bounds.left() == pane.center().x
                    && q.bounds.right() == pane.right())
        );
    });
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
        strip.drag(cx, point(original[2].right() - px(3.), start.y));
        let between = point(original[3].right(), original[3].center().y);
        strip.drag(cx, between);
        let preview = strip.tabs(cx, 140, ids);
        let gap = strip.frame(cx, 0, |win, _| win.find(("tab-gap", right)).bounds());
        assert!(preview[3].right() <= gap.left() && preview[4].left() >= gap.right());
        assert!(preview[4].left() > original[4].left());
        assert_same_slots(
            [preview[0], preview[1], preview[2]],
            [original[0], original[1], original[2]],
        );
        assert_eq!(strip.order(cx, 0), [0, 1, 2]);
        assert_eq!(strip.order(cx, right), [4, 3]);
        strip.release(cx, between);
        assert_eq!(strip.order(cx, 0), [1, 2]);
        assert_eq!(strip.order(cx, right), [4, 0, 3]);
        assert_same_slots(
            strip.tabs(cx, 140, [4, 0, 3]),
            [preview[3], gap, preview[4]],
        );
        strip.frame(cx, 0, |win, _| {
            assert!(win.find_all(("tab-gap", right)).is_empty())
        });
    }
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
                .take_while(|&&id| !win.find_all(("tab", id)).is_empty())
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
