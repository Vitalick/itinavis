use super::*;
use itinavis::Axis::{Columns, Rows};

async fn four_panes(cx: &mut TestAppContext) -> Strip {
    let strip = Strip::new(cx, 1).await;
    strip.frame(cx, 0, |win, cx| {
        strip.workspace.update(cx, |w, cx| {
            w.settings.bars.vertical = true;
            w.split(Columns, win, cx);
            w.split(Rows, win, cx);
            w.select_tab(0, win, cx);
            w.split(Rows, win, cx);
        })
    });
    cx.run_until_parked();
    strip
}

fn divider_points(win: &Window, axis: itinavis::Axis) -> [Point<Pixels>; 2] {
    let [tl, tr, bl, br] = [0usize, 1, 3, 2].map(|id| win.find(("pane", id)).bounds());
    match axis {
        Columns => [(tl, tr), (bl, br)]
            .map(|(left, right)| point((left.right() + right.left()) / 2., left.center().y)),
        Rows => [(tl, bl), (tr, br)]
            .map(|(top, bottom)| point(top.center().x, (top.bottom() + bottom.top()) / 2.)),
    }
}

fn check_hover(strip: &Strip, cx: &mut TestAppContext, axis: itinavis::Axis, joined: bool) {
    strip.frame(cx, 0, |win, cx| {
        let points = divider_points(win, axis);
        for (index, position) in points.into_iter().enumerate() {
            win.simulate_mouse_move(position, cx);
            win.render_frame(cx);
            let highlighted = points.map(|p| {
                let p = p.scale(win.scale_factor());
                win.painted_quads().iter().any(|q| {
                    q.background.as_solid() == Some(cx.theme().link.opacity(0.25))
                        && q.content_mask.bounds.contains(&p)
                        && q.bounds.contains(&p)
                })
            });
            assert_eq!(
                highlighted,
                [index == 0 || joined, index == 1 || joined],
                "{axis:?} from {position:?}, joined={joined}"
            );
        }
        let away = win.find(("pane", 0usize)).bounds().center();
        win.simulate_mouse_move(away, cx);
        win.render_frame(cx);
        assert!(win.try_find("divider-line").is_none());
    });
}

#[gpui_kit::test]
async fn grid_hover_spans_each_connected_line(cx: &mut TestAppContext) {
    let strip = four_panes(cx).await;
    for axis in [Columns, Rows] {
        check_hover(&strip, cx, axis, true);
    }
}

#[gpui_kit::test]
async fn grid_snaps_on_a_fresh_drag_from_the_opposite_side_after_restore(cx: &mut TestAppContext) {
    let strip = four_panes(cx).await;
    for axis in [Columns, Rows] {
        let offset = |n| match axis {
            Columns => point(px(n), px(0.)),
            Rows => point(px(0.), px(n)),
        };
        let [first, second] = strip.frame(cx, 0, |win, _| divider_points(win, axis));
        strip.begin(cx, second);
        cx.background_executor
            .advance_clock(itinavis_files_ui::CONTEXT_HOLD);
        cx.run_until_parked();
        strip.drag(cx, second + offset(-38.));
        strip.release(cx, second + offset(-38.));

        strip.frame(cx, 0, |win, cx| {
            strip.workspace.update(cx, |w, cx| {
                w.secondary_window = false;
                w.settings.restore_layout = true;
                w.settings.ask_at_start = false;
                let layout = w.layout.clone();
                let ratios = w.ratios.clone();
                w.save_layout(cx);
                assert!(w.restore_layout(false, win, cx));
                assert_eq!(w.layout, layout);
                assert_eq!(w.ratios, ratios);
            });
        });
        cx.run_until_parked();
        check_hover(&strip, cx, axis, false);
        // Release three pixels short of the other half without holding again.
        strip.begin(cx, first);
        strip.drag(cx, first + offset(-35.));
        strip.release(cx, first + offset(-35.));
        let [a, b] = strip.frame(cx, 0, |win, _| divider_points(win, axis));
        let at = |p: Point<Pixels>| if axis == Columns { p.x } else { p.y };
        assert_eq!(at(a), at(b), "{axis:?}");
        assert!((at(b) - at(second) + px(38.)).abs() <= px(1.));
        for direction in [Columns, Rows] {
            check_hover(&strip, cx, direction, true);
        }
    }
}

#[gpui_kit::test]
async fn pane_tools_follow_the_pane_menu_without_moving_the_sidebar(cx: &mut TestAppContext) {
    let strip = Strip::new(cx, 1).await;
    let rail = strip.frame(cx, 0, |win, cx| {
        let rail = win.find("workspace-rail").bounds();
        strip.workspace.update(cx, |w, cx| {
            w.settings.bars.vertical = true;
            cx.notify();
        });
        rail
    });
    strip.frame(cx, 0, |win, cx| {
        assert_eq!(win.find("workspace-rail").bounds(), rail);
        assert!(win.try_find("side-tools").is_none());
        strip.workspace.update(cx, |w, cx| w.split(Rows, win, cx));
    });
    cx.run_until_parked();
    strip.frame(cx, 0, |win, cx| {
        assert_eq!(win.find("workspace-rail").bounds(), rail);
        assert!(win.try_find("side-tools").is_none());
        assert_ne!(strip.workspace.read(cx).active, 0);
        win.right_click(("tab-add", 0usize), cx);
    });
    cx.run_until_parked();
    strip.frame(cx, 150, |win, cx| {
        assert_eq!(strip.workspace.read(cx).active, 0);
        let mut menu = win.within("popup-menu");
        assert!(menu.find("shortcut-F5").visible());
        assert!(menu.find("shortcut-F8").visible());
        menu.click("shortcut-F7", cx);
    });
    cx.run_until_parked();
    strip.frame(cx, 150, |win, cx| assert!(win.has_active_dialog(cx)));
}

#[gpui_kit::test]
async fn single_pane_and_grid_offer_file_actions_from_the_pane_menu(cx: &mut TestAppContext) {
    let single = Strip::new(cx, 1).await;
    single.frame(cx, 0, |_, cx| {
        single.workspace.update(cx, |w, cx| {
            w.settings.bars.vertical = true;
            cx.notify();
        });
    });
    let grid = four_panes(cx).await;
    for (strip, id) in [(&single, 0usize), (&grid, 1)] {
        strip.frame(cx, 0, |win, cx| {
            win.activate_window();
            assert!(win.try_find("side-tools").is_none());
            win.right_click(("tab-add", id), cx);
        });
        cx.run_until_parked();
        strip.frame(cx, 150, |win, cx| {
            assert_eq!(strip.workspace.read(cx).active, id);
            let menu = win.within("popup-menu");
            for key in ["shortcut-F5", "shortcut-F6", "shortcut-F7", "shortcut-F8"] {
                assert!(menu.find(key).visible());
            }
        });
    }
}

#[gpui_kit::test]
async fn grid_dividers_move_both_axes_and_split_or_snap_a_held_segment(cx: &mut TestAppContext) {
    let strip = four_panes(cx).await;
    let panes = |cx: &mut TestAppContext| {
        strip.frame(cx, 0, |win, _| {
            [0usize, 1, 3, 2].map(|id| win.find(("pane", id)).bounds())
        })
    };
    let initial = panes(cx);
    strip.frame(cx, 0, |win, _| {
        assert!(win.try_find("side-tools").is_none());
        assert_eq!(
            win.find("workspace-rail").bounds().right(),
            win.find(("workspace-split", 1usize)).bounds().left()
        );
    });
    let gap = initial[1].left() - initial[0].right();
    assert!(gap > px(0.));
    assert_eq!(gap, initial[2].top() - initial[0].bottom());
    // A group dropped over the gap between panes has no valid destination.
    let grip = strip.frame(cx, 0, |win, _| win.find(("grip", 0usize)).bounds().center());
    let junction = point(initial[1].left() - gap / 2., initial[2].top() - gap / 2.);
    strip.begin(cx, grip);
    strip.drag(cx, junction);
    strip.release(cx, junction);
    assert_eq!(panes(cx), initial);
    for horizontal in [false, true] {
        let edges = |cx: &mut TestAppContext| {
            let [_, tr, bl, br] = panes(cx);
            if horizontal {
                (
                    bl.top(),
                    br.top(),
                    point(br.center().x, br.top() - gap / 2.),
                )
            } else {
                (
                    tr.left(),
                    br.left(),
                    point(br.left() - gap / 2., br.center().y),
                )
            }
        };
        let offset = |n| {
            if horizontal {
                point(px(0.), px(n))
            } else {
                point(px(n), px(0.))
            }
        };
        let (original, peer, start) = edges(cx);
        assert_eq!(original, peer);
        strip.begin(cx, start);
        strip.drag(cx, start + offset(-42.));
        strip.frame(cx, 0, |win, _| {
            let line = win.find("divider-line").bounds();
            let axis = if horizontal { Rows } else { Columns };
            for position in divider_points(win, axis) {
                assert!(line.contains(&position), "{line:?} {position:?}");
            }
        });
        let (a, b, _) = edges(cx);
        assert_eq!(a, b);
        assert!(
            (a - original + px(42.)).abs() <= px(1.),
            "{a:?} {original:?}"
        );
        strip.release(cx, start + offset(-42.));
        let (a, b, start) = edges(cx);
        assert_eq!(a, b);
        strip.begin(cx, start);
        cx.background_executor
            .advance_clock(itinavis_files_ui::CONTEXT_HOLD);
        cx.run_until_parked();
        strip.frame(cx, 0, |win, _| {
            let highlight = win.find("divider-segment").bounds();
            assert!(highlight.contains(&start), "{highlight:?} {start:?}");
            let other = win.find(("pane", 0usize)).bounds().center();
            assert!(if horizontal {
                highlight.left() > other.x
            } else {
                highlight.top() > other.y
            });
        });
        strip.drag(cx, start + offset(-34.));
        strip.release(cx, start + offset(-34.));
        let (fixed, moved, next) = edges(cx);
        assert_eq!(fixed, a);
        assert!((moved - b + px(34.)).abs() <= px(1.));
        strip.begin(cx, next);
        cx.background_executor
            .advance_clock(itinavis_files_ui::CONTEXT_HOLD);
        cx.run_until_parked();
        strip.drag(cx, start + offset(-3.));
        strip.release(cx, start + offset(-3.));
        let (fixed, snapped, start) = edges(cx);
        assert_eq!(fixed, snapped);
        let before = panes(cx);
        strip.begin(cx, start);
        strip.drag(cx, start + offset(65.));
        strip.frame(cx, 0, |win, cx| win.press("escape", cx));
        strip.release(cx, start + offset(65.));
        assert_eq!(panes(cx), before);
    }

    // Splitting from the keyboard during a drag must not be undone by release.
    let start = strip.frame(cx, 0, |win, _| {
        win.find(("divider", 1usize)).bounds().center()
    });
    let end = start + point(px(48.), px(48.));
    strip.begin(cx, start);
    strip.drag(cx, end);
    strip.frame(cx, 0, |win, cx| {
        strip
            .workspace
            .update(cx, |w, cx| w.split(Columns, win, cx))
    });
    strip.release(cx, end);
    cx.update(|cx| assert_eq!(strip.workspace.read(cx).layout.panes().len(), 5));
}
