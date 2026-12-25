//! Verify the real D3D11 pixels across a split, including the pane without focus.
use super::*;
use gpui_kit::{
    App, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Window,
};

pub(super) fn check(
    workspace: &Entity<Workspace>,
    win: &mut Window,
    cx: &mut App,
    output: &Path,
    file: &str,
) -> Result<(), String> {
    let right = workspace.read(cx).layout.panes()[1];
    let groups = [0, right];
    let save = |stage: &str, win: &Window, cx: &App| {
        let image = win.render_to_image().map_err(|e| e.to_string())?;
        let w = workspace.read(cx);
        for group in groups {
            let strip = win
                .find(("strip", group))
                .bounds()
                .scale(win.scale_factor());
            // While dragging, the source face is absent and the drag caption
            // can cover the destination seam. Check the faces separately below.
            if cx.has_active_drag() {
                continue;
            }
            let tab = win
                .find(("tab", w.groups[&group].active))
                .bounds()
                .scale(win.scale_factor());
            let seam = if w.settings.tab_bar.bottom {
                assert_eq!(tab.top(), strip.top());
                strip.top()
            } else {
                assert_eq!(tab.bottom(), strip.bottom());
                strip.bottom()
            }
            .as_f32()
            .round() as u32;
            let left = tab.left().as_f32().round() as u32 + 8;
            let end = tab.right().as_f32().round() as u32 - 8;
            let mut delta = 0u32;
            for x in left..end {
                let above = image.get_pixel(x, seam - 1);
                let below = image.get_pixel(x, seam);
                for i in 0..3 {
                    delta += u32::from(above[i].abs_diff(below[i]));
                }
            }
            let mean = delta as f32 / (3 * (end - left)) as f32;
            println!("{file} {stage} pane {group}: seam at {seam}, mean RGB delta {mean:.2}");
            assert!(mean <= 2., "visible seam under tab {tab:?}");
        }
        image
            .save(output.join(file.replace(".png", &format!("-{stage}.png"))))
            .map_err(|e| e.to_string())
    };
    // Sample the final pointer states on the real renderer. The timed tests
    // exercise intermediate frames in the simulated window.
    let active = workspace.read(cx).active;
    let tab = workspace.read(cx).groups[&0]
        .tabs
        .iter()
        .copied()
        .find(|&id| id != active)
        .unwrap();
    let height = |win: &Window| win.find(("tab", tab)).bounds().size.height;
    let rest = height(win);
    let position = win.find(("tab", tab)).bounds().center();
    win.simulate_mouse_move(position, cx);
    win.render_frame(cx);
    let hover = height(win);
    assert!(hover > rest);
    save("hover", win, cx)?;
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.render_frame(cx);
    assert!(height(win) > hover);
    assert!(height(win) < win.find(("tab", active)).bounds().size.height);
    save("press", win, cx)?;
    let away = point(px(1.), px(1.));
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: away,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.simulate_mouse_move(away, cx);
    win.render_frame(cx);
    assert_eq!(height(win), rest);
    assert_eq!(workspace.read(cx).active, active);
    workspace.update(cx, |w, cx| {
        w.select_tab(w.groups[&right].active, win, cx);
    });
    win.render_frame(cx);
    let source = workspace.read(cx).active;
    save("right", win, cx)?;
    // Insert between two neighbours, then put the tab back on the right.
    for dest in groups {
        let start = win.find(("tab", source)).bounds().center();
        let receiver = &workspace.read(cx).groups[&dest].tabs;
        let target = win.find(("tab", receiver[usize::from(dest == 0)])).bounds();
        let end = point(target.left() + px(12.), target.center().y);
        let button = MouseButton::Left;
        win.simulate_mouse_move(start, cx);
        win.render_frame(cx);
        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: start,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        // Capture the first animated frame on the left. Returning to the
        // right exercises reduced motion through the same drop path.
        cx.set_reduce_motion(dest != 0);
        for position in [point(start.x + px(12.), start.y), end, end] {
            win.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: Some(button),
                    ..Default::default()
                }),
                cx,
            );
            win.render_frame(cx);
        }
        assert!(win.try_find(("tab", source)).is_none());
        assert!(win.try_find(("tab-hidden", source)).is_none());
        assert!(win.try_find(("tab-gap", dest)).is_some());
        if dest == 0 {
            let opening = win.find(("tab-gap", dest)).bounds();
            save("opening", win, cx)?;
            cx.set_reduce_motion(true);
            win.render_frame(cx);
            assert!(opening.size.width < win.find(("tab-gap", dest)).bounds().size.width);
        }
        let preview = win.find(("tab-gap", dest)).bounds();
        assert!(win.try_find(("tab", source)).is_none());
        if dest == 0 {
            save("insert", win, cx)?;
        }
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position: end,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.simulate_mouse_move(point(px(0.), px(0.)), cx);
        win.render_frame(cx);
        assert_eq!(workspace.read(cx).groups[&dest].active, source);
        let placed = win.find(("tab", source)).bounds();
        assert!((placed.left() - preview.left()).abs() <= px(1.));
        assert_eq!(placed.size.height, preview.size.height);
        if dest == 0 {
            save("placed", win, cx)?;
            workspace.update(cx, |w, cx| {
                w.settings.tab_bar.bottom = true;
                cx.notify();
            });
            win.render_frame(cx);
            save("bottom", win, cx)?;
            workspace.update(cx, |w, cx| {
                w.settings.tab_bar.bottom = false;
                cx.notify();
            });
            win.render_frame(cx);
        }
    }
    let start = win.find(("grip", 0usize)).bounds().center();
    let position = win.find(("body", right)).bounds().center();
    win.simulate_mouse_move(start, cx);
    win.render_frame(cx);
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: start,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            pressed_button: Some(MouseButton::Left),
            position,
            ..Default::default()
        }),
        cx,
    );
    win.render_frame(cx);
    assert!(win.find("pane-drag-preview").visible());
    save("pane-drag", win, cx)?;
    Workspace::cancel_tab_capture(win, cx);
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    workspace.update(cx, |w, cx| w.select_tab(0, win, cx));
    Ok(())
}
