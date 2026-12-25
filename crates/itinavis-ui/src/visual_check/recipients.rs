//! Hidden D3D11 snapshots using local loopback sessions only.
use super::*;
use gpui_kit::{AnyWindowHandle, AsyncApp, Context, Window};

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn recipients_en() {
    workspace_snapshots(Sample::Recipients("en"));
}

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn recipients_ru() {
    workspace_snapshots(Sample::Recipients("ru"));
}

pub(super) fn populate(w: &mut Workspace, win: &mut Window, cx: &mut Context<Workspace>) {
    w.settings.tab_bar.width = crate::settings::TabWidth::Equal;
    w.create_tab(0, None, win, cx);
    w.create_tab(1, None, win, cx);
    for slot in w.files.values_mut() {
        let owner = cx.weak_entity();
        slot.shell = Some(cx.new(|cx| crate::terminal::Shell::for_recipient_snapshot(owner, cx)));
        slot.terminal_tab = true;
    }
    w.select_tab(0, win, cx);
}

pub(super) async fn check(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    output: &Path,
    language: &str,
) -> Result<(), String> {
    for (width, height, appearance, suffix) in [
        (1060., 700., Appearance::Light, ""),
        (560., 560., Appearance::Dark, "-narrow"),
    ] {
        cx.update_window(window, |_, win, cx| {
            win.resize(size(px(width), px(height)));
            appearance.apply(win, cx);
        })
        .map_err(|e| e.to_string())?;
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if suffix.is_empty() {
                win.click("command-targets", cx);
                win.click("send-series", cx);
                win.click(("destination", 1usize), cx);
                win.click(("destination", 0usize), cx);
                win.simulate_mouse_move(point(px(0.), px(0.)), cx);
                win.render_frame(cx);
            }
            assert_eq!(win.find(("group", 0usize)).indeterminate(), Some(true));
            for id in 0usize..3 {
                assert_eq!(win.find(("destination", id)).checked(), Some(id < 2));
                assert_eq!(win.try_find(("recipient-underline", id)).is_some(), id < 2);
                let dot = win.find(("tab-status", id)).bounds().center();
                assert_eq!(
                    win.find((
                        if id < 2 {
                            "tab-command-target"
                        } else {
                            "tab-terminal-icon"
                        },
                        id
                    ))
                    .bounds()
                    .contains(&dot),
                    !suffix.is_empty()
                );
            }
            let popup = win.find("command-recipients").bounds();
            let note = win.find("recipient-note").bounds();
            let clear = win.find("command-clear").bounds();
            win.render_to_image()
                .map_err(|e| e.to_string())?
                .save(output.join(format!("recipients{suffix}-{language}.png")))
                .map_err(|e| e.to_string())?;
            // Compare rendered edges. Fractional DPI can produce different
            // logical sums for a parent and its last child at the same pixel.
            let edge = |value: gpui_kit::Pixels| (f32::from(value) * win.scale_factor()).round();
            if edge(note.bottom()) > edge(popup.bottom())
                || edge(clear.right()) > edge(popup.right())
            {
                return Err(format!(
                    "Clipped recipients{suffix}: {note:?} or {clear:?} outside {popup:?}"
                ));
            }
            Ok(())
        })
        .map_err(|e| e.to_string())??;
    }
    use gpui_kit::component::ActiveTheme;
    // Show the actual floating tab at the same density in both languages.
    cx.update_window(window, |_, win, cx| {
        use gpui_kit::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
        win.press("escape", cx);
        win.set_scale_factor(1.);
        win.render_frame(cx);
        win.render_frame(cx);
        let mut frames = Vec::new();
        let capture = |win: &Window| {
            let frame = win.render_to_image().map_err(|e| e.to_string())?;
            Ok::<_, String>(image::imageops::crop_imm(&frame, 0, 0, 560, 560).to_image())
        };
        frames.push((capture(win)?, 1350));
        let start = win.find(("tab", 1usize)).bounds().center();
        let end = point(start.x + px(44.), start.y + px(106.));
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
        let move_tab = |win: &mut Window, position, cx: &mut gpui_kit::App| {
            win.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    pressed_button: Some(MouseButton::Left),
                    position,
                    ..Default::default()
                }),
                cx,
            );
            win.render_frame(cx);
        };
        let lift = start + point(px(12.), px(0.));
        move_tab(win, lift, cx);
        for n in 1..=12 {
            let position = lift + (end - lift) * (n as f32 / 12.);
            move_tab(win, position, cx);
            frames.push((capture(win)?, if n == 12 { 1550 } else { 42 }));
        }
        let tab = win.find(("floating-tab", 1usize)).bounds();
        assert!(tab.contains(&end));
        let recipient = win.within(("floating-tab", 1usize)).find(("recipient-underline", 1usize));
        assert!(recipient.visible());
        assert!(tab.contains(&recipient.bounds().center()));
        assert!(tab.size.width > win.find(("tab", 1usize)).bounds().size.width);
        let bounds = tab.scale(win.scale_factor());
        assert!(!win.painted_quads().iter().any(|q| {
            bounds.contains(&q.bounds.center())
                && q.bounds.size.width.as_f32() > bounds.size.width.as_f32() * 0.6
                && q.bounds.size.height.as_f32() <= 2.5 * win.scale_factor()
                && matches!(q.background.as_solid(), Some(color) if color == cx.theme().primary || color == cx.theme().link)
        }));
        frames.last().unwrap().0.save(output.join(format!("tab-drag-{language}.png")))
            .map_err(|e| e.to_string())?;
        let pane = win.find(("pane", 0usize)).bounds();
        let drop = point(pane.center().x, pane.bottom() - px(12.));
        for n in 1..=20 {
            let t = n as f32 / 20.;
            let position = end + (drop - end) * (t * t * (3. - 2. * t));
            move_tab(win, position, cx);
            frames.push((capture(win)?, if n == 20 { 750 } else { 38 }));
        }
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: drop,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.render_frame(cx);
        win.render_frame(cx);
        let first = win.within(("tab", 0usize)).find(("recipient-underline", 0usize)).bounds();
        let moved = win.within(("tab", 1usize)).find(("recipient-underline", 1usize)).bounds();
        assert!(first.bottom() < moved.top());
        frames.push((capture(win)?, 2300));
        super::animation::animate(&output.join(format!("tab-drag-demo-{language}.png")), &frames);
        Ok::<(), String>(())
    })
    .map_err(|e| e.to_string())??;
    Ok(())
}
