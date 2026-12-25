//! Record only the two application surfaces. No desktop or other apps enter the frames.
use super::*;
use gpui_kit::{QuitMode, test::TestEventExt};
use image::{Rgba, RgbaImage, imageops::overlay};

#[test]
#[ignore = "Run alone on Windows with D3D11. Opens a temporary Itinavis window."]
fn detach_en() {
    snapshot("en", Scene::Windows);
}

#[test]
#[ignore = "Run alone on Windows with D3D11. Opens a temporary Itinavis window."]
fn detach_ru() {
    snapshot("ru", Scene::Windows);
}

fn desktop(source: &RgbaImage, detached: Option<&RgbaImage>) -> RgbaImage {
    let mut surface = RgbaImage::from_pixel(1200, 680, Rgba([39, 45, 63, 255]));
    let mut place = |image: &RgbaImage, x, y| {
        let border = RgbaImage::from_pixel(762, 482, Rgba([95, 102, 127, 255]));
        overlay(&mut surface, &border, x - 1, y - 1);
        overlay(&mut surface, image, x, y);
    };
    place(source, 24, 24);
    if let Some(window) = detached {
        place(window, 416, 176);
    }
    surface
}

pub(super) async fn record(
    workspace: &Entity<Workspace>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
    output: &Path,
    lang: &str,
) {
    let mut frames = Vec::new();
    cx.update(|cx| cx.set_quit_mode(QuitMode::Explicit));
    let original = cx
        .update_window(window, |_, win, cx| {
            win.set_scale_factor(1.);
            win.render_frame(cx);
            let id = 1usize;
            let pane = workspace.read(cx).files[&id].pane.entity_id();
            let start = win.find(("tab", id)).bounds().center();
            let end = point(px(748.), px(205.));
            tabs::drag(win, cx, start, end, |win, ms| {
                frames.push((desktop(&tabs::frame(win, 480), None), ms));
            });
            // Release outside in the same event turn, before the queued preview opens.
            let outside = point(px(780.), end.y);
            assert!(outside.x > win.viewport_size().width);
            win.pointer_move(outside, Some(MouseButton::Left), cx);
            win.pointer_up(outside, MouseButton::Left, cx);
            pane
        })
        .unwrap();
    let mut pair = None;
    for _ in 0..50 {
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;
        pair = cx.update(|cx| {
            let other = Workspace::workspaces(cx)
                .find(|w| w != workspace && !w.read(cx).files.is_empty())?;
            let handle = cx.windows().into_iter().find(|h| *h != window)?;
            Some((handle, other))
        });
        if pair.is_some() {
            break;
        }
    }
    let (other, detached) = pair.expect("the tab must open in a separate window");
    cx.update_window(other, |_, win, cx| {
        let w = detached.read(cx);
        assert_eq!(w.files.len(), 1);
        assert_eq!(w.files[&w.active].pane.entity_id(), original);
        win.resize(size(px(760.), px(480.)));
    })
    .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(380))
        .await;
    let left = cx
        .update_window(window, |_, win, cx| {
            assert_eq!(workspace.read(cx).files.len(), 3);
            win.set_scale_factor(1.);
            win.render_frame(cx);
            win.render_frame(cx);
            tabs::frame(win, 480)
        })
        .unwrap();
    cx.update_window(other, |_, win, cx| {
        win.set_scale_factor(1.);
        win.render_frame(cx);
        win.render_frame(cx);
        let right = tabs::frame(win, 480);
        let both = desktop(&left, Some(&right));
        both.save(output.join(format!("detach-{lang}.png")))
            .unwrap();
        frames.push((both, 2100));
        let grab = win
            .find(("tab", detached.read(cx).active))
            .bounds()
            .center();
        win.pointer_down(grab, MouseButton::Left, cx);
        win.pointer_move(grab + point(px(12.), px(4.)), Some(MouseButton::Left), cx);
        win.render_frame(cx);
        assert!(cx.has_active_drag());
    })
    .unwrap();
    // Deliver the return drag to the receiving window, just as GPUI does when
    // it forwards events to the window under the pointer.
    cx.update_window(window, |_, win, cx| {
        win.set_scale_factor(1.);
        win.render_frame(cx);
        let first = win.find(("tab", 0usize)).bounds();
        let end = point(first.right() - px(4.), first.center().y);
        let from = point(px(525.), px(210.));
        for step in 1..=16 {
            let t = step as f32 / 16.;
            let p = from + (end - from) * (t * t * (3. - 2. * t));
            win.pointer_move(p, Some(MouseButton::Left), cx);
            win.render_frame(cx);
            frames.push((
                desktop(&tabs::frame(win, 480), None),
                if step == 16 { 800 } else { 42 },
            ));
        }
        win.pointer_up(end, MouseButton::Left, cx);
    })
    .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(350))
        .await;
    cx.update_window(window, |_, win, cx| {
        let w = workspace.read(cx);
        assert_eq!(w.files.len(), 4);
        assert_eq!(w.files[&w.active].pane.entity_id(), original);
        assert_eq!(cx.windows(), [window]);
        win.set_scale_factor(1.);
        win.render_frame(cx);
        win.render_frame(cx);
        frames.push((desktop(&tabs::frame(win, 480), None), 1900));
    })
    .unwrap();
    super::super::animation::animate(&output.join(format!("detach-demo-{lang}.png")), &frames);
}
