//! Record the actual docking previews and check tab membership after each drop.
use super::*;
use gpui_kit::{App, test::TestEventExt};
use image::RgbaImage;

#[test]
#[ignore = "Run alone on Windows with D3D11"]
fn arrange_en() {
    snapshot("en", Scene::Tabs);
}

#[test]
#[ignore = "Run alone on Windows with D3D11"]
fn arrange_ru() {
    snapshot("ru", Scene::Tabs);
}

#[track_caller]
pub(super) fn frame(win: &Window, height: u32) -> RgbaImage {
    assert_eq!(win.scale_factor(), 1.);
    let image = win.render_to_image().unwrap();
    image::imageops::crop_imm(&image, 0, 0, 760, height).to_image()
}

pub(super) fn drag(
    win: &mut Window,
    cx: &mut App,
    start: Point<Pixels>,
    end: Point<Pixels>,
    mut record: impl FnMut(&Window, u16),
) {
    win.simulate_mouse_move(start, cx);
    win.render_frame(cx);
    record(win, 850);
    win.pointer_down(start, MouseButton::Left, cx);
    win.pointer_move(start + point(px(10.), px(0.)), Some(MouseButton::Left), cx);
    win.render_frame(cx);
    for step in 1..=16 {
        let t = step as f32 / 16.;
        let p = start + (end - start) * (t * t * (3. - 2. * t));
        win.pointer_move(p, Some(MouseButton::Left), cx);
        win.render_frame(cx);
        assert!(cx.has_active_drag());
        record(win, if step == 16 { 750 } else { 40 });
    }
}

fn dock(
    win: &mut Window,
    cx: &mut App,
    start: Point<Pixels>,
    end: Point<Pixels>,
    frames: &mut Vec<(RgbaImage, u16)>,
) {
    drag(win, cx, start, end, |win, ms| {
        frames.push((frame(win, 760), ms))
    });
    win.pointer_up(end, MouseButton::Left, cx);
    win.render_frame(cx);
    win.render_frame(cx);
    assert!(!cx.has_active_drag());
    frames.push((frame(win, 760), 1100));
}

pub(super) fn record(
    workspace: &Entity<Workspace>,
    win: &mut Window,
    cx: &mut App,
    output: &Path,
    lang: &str,
) {
    let save = |name: &str, frames: &[(RgbaImage, u16)]| {
        super::super::animation::animate(&output.join(format!("{name}-demo-{lang}.png")), frames);
        frames
            .last()
            .unwrap()
            .0
            .save(output.join(format!("{name}-{lang}.png")))
            .unwrap();
    };
    let mut frames = vec![];
    let pane = |win: &Window, id: usize| win.find(("pane", id)).bounds();
    let w = workspace.read(cx);
    assert_eq!(w.groups[&0].tabs, [0, 1, 2, 3]);
    let original = [0, 1, 2, 3].map(|id| w.files[&id].pane.entity_id());
    for (id, target) in [(1usize, 0), (2, 0), (3, 1)] {
        let start = win.find(("tab", id)).bounds().center();
        let bounds = pane(win, workspace.read(cx).group(target));
        let end = if id == 1 {
            point(bounds.right() - px(12.), bounds.center().y)
        } else {
            point(bounds.center().x, bounds.bottom() - px(12.))
        };
        dock(win, cx, start, end, &mut frames);
        let w = workspace.read(cx);
        assert_eq!(w.groups.len(), id + 1);
        assert_eq!(w.groups[&w.group(id)].tabs, [id]);
        if id == 1 {
            // At this point the left pane still contains three tabs. Swap
            // the entire group and restore it before continuing the split.
            let (left, right) = (w.group(0), w.group(1));
            let mut swap = vec![];
            for to_right in [true, false] {
                let grip = win.find(("grip", left)).bounds().center();
                dock(win, cx, grip, pane(win, right).center(), &mut swap);
                assert_eq!(workspace.read(cx).groups[&left].tabs, [0, 2, 3]);
                assert_eq!(pane(win, left).left() > pane(win, right).left(), to_right);
                if to_right {
                    save("move-pane", &swap);
                }
            }
        }
    }
    let w = workspace.read(cx);
    let [tl, tr, bl, br] = [0, 1, 2, 3].map(|id| {
        assert_eq!(w.files[&id].pane.entity_id(), original[id]);
        pane(win, w.group(id))
    });
    assert!(tl.right() <= tr.left() && bl.right() <= br.left());
    assert!(tl.bottom() <= bl.top() && tr.bottom() <= br.top());
    frames.last_mut().unwrap().1 = 2300;
    save("four-panes", &frames);
}
