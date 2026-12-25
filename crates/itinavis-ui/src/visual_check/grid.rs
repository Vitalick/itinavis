//! Render the guide's held divider using the real Windows renderer and virtual folders.
mod tabs;
mod windows;

use super::*;
use gpui_kit::{AnyWindowHandle, AsyncApp, Entity};
use gpui_kit::{
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, Window,
};
use itinavis_files_ui::FileLayout;

#[test]
#[ignore = "Run alone on Windows with D3D11 to capture the English guide"]
fn workspace_grid_en() {
    snapshot("en", Scene::Dividers);
}

#[test]
#[ignore = "Run alone on Windows with D3D11 to capture the Russian guide"]
fn workspace_grid_ru() {
    snapshot("ru", Scene::Dividers);
}

#[derive(Clone, Copy)]
enum Scene {
    Dividers,
    Tabs,
    Windows,
}

fn snapshot(language: &'static str, scene: Scene) {
    let (send, receive) = mpsc::channel();
    application()
        .with_assets(crate::icons::Icons)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::icons::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            let mut settings = Settings::read();
            settings.language = language;
            settings.configured = true;
            settings.restore_layout = false;
            settings.appearance = Appearance::Dark;
            settings.show_tabs = true;
            settings.tab_bar.hide_single = false;
            settings.edit_panes(None, |pane| pane.drive_bar = false);
            settings.save().unwrap();
            let options = WindowOptions {
                show: false,
                focus: false,
                ..Default::default()
            };
            let opened = gpui_kit::open_window(options, cx, move |win, cx| {
                let paths = if language == "en" {
                    [
                        "/Projects/Editor",
                        "/Assets/Design",
                        "/Projects/Library",
                        "/Assets/Artwork",
                    ]
                } else {
                    [
                        "/Проекты/Редактор",
                        "/Материалы/Дизайн",
                        "/Проекты/Библиотека",
                        "/Материалы/Графика",
                    ]
                };
                let folder = |id: usize| Location {
                    source: Arc::new(Examples),
                    path: paths[id].into(),
                };
                let workspace = cx.new(|cx| Workspace::open_workspace(folder(0), true, win, cx));
                workspace.update(cx, |w, cx| {
                    if matches!(scene, Scene::Dividers) {
                        for (id, axis) in [(0, Axis::Columns), (0, Axis::Rows), (1, Axis::Rows)] {
                            let pane = w.split_leaf(id, axis);
                            w.add_files(pane, folder(pane), win, cx);
                        }
                    } else {
                        for i in 1..paths.len() {
                            w.create_tab(i - 1, Some(folder(i)), win, cx);
                        }
                    }
                    w.select_tab(0, win, cx);
                    for slot in w.files.values() {
                        slot.pane
                            .update(cx, |p, cx| p.set_server_name("Atlas".into(), cx));
                    }
                    w.files[&1]
                        .pane
                        .update(cx, |p, cx| p.set_layout(FileLayout::SmallIcons, cx));
                    w.files[&3]
                        .pane
                        .update(cx, |p, cx| p.set_layout(FileLayout::LargeIcons, cx));
                });
                workspace
            });
            cx.spawn(async move |cx| {
                let (window, workspace) = opened.await.unwrap();
                cx.update_window(window, |_, win, _| {
                    let height = if matches!(scene, Scene::Windows) {
                        480.
                    } else {
                        760.
                    };
                    win.resize(size(px(760.), px(height)));
                })
                .unwrap();
                for _ in 0..50 {
                    cx.background_executor()
                        .timer(Duration::from_millis(60))
                        .await;
                    if cx
                        .update_window(window, |_, win, cx| {
                            win.set_scale_factor(1.);
                            win.render_frame(cx);
                            win.find_all("workspace-aura").len() == 1
                                && workspace
                                    .read(cx)
                                    .files
                                    .values()
                                    .all(|slot| slot.pane.read(cx).ready())
                        })
                        .unwrap()
                    {
                        break;
                    }
                }
                if !matches!(scene, Scene::Dividers) {
                    // Visit each folder before recording so its file icons have loaded.
                    for id in (0..4).rev() {
                        cx.update_window(window, |_, win, cx| {
                            win.set_scale_factor(1.);
                            workspace.update(cx, |w, cx| w.select_tab(id, win, cx));
                            win.render_frame(cx);
                        })
                        .unwrap();
                        cx.background_executor()
                            .timer(Duration::from_millis(180))
                            .await;
                    }
                }
                let output = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
                match scene {
                    Scene::Dividers => dividers(window, cx, &output, language).await,
                    Scene::Tabs => cx
                        .update_window(window, |_, win, cx| {
                            win.set_scale_factor(1.);
                            win.render_frame(cx);
                            tabs::record(&workspace, win, cx, &output, language)
                        })
                        .unwrap(),
                    Scene::Windows => {
                        windows::record(&workspace, window, cx, &output, language).await
                    }
                }
                cx.update_window(window, |_, win, _| win.remove_window())
                    .unwrap();
                send.send(()).unwrap();
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    receive.try_recv().unwrap();
}

async fn dividers(window: AnyWindowHandle, cx: &mut AsyncApp, output: &Path, language: &str) {
    let mut frames = Vec::new();
    for axis in [Axis::Columns, Axis::Rows] {
        let cursor = resize_cursor(axis);
        let capture = |win: &Window, pressed: bool| {
            assert_eq!(win.scale_factor(), 1.);
            let frame = win.render_to_image().unwrap();
            let mut image = image::imageops::crop_imm(&frame, 0, 0, 760, 760).to_image();
            let p = win.mouse_position();
            let pointer = if pressed { &cursor.1 } else { &cursor.0 };
            image::imageops::overlay(
                &mut image,
                pointer,
                p.x.as_f32().round() as i64 - 18,
                p.y.as_f32().round() as i64 - 18,
            );
            image
        };
        let (fixed, start) = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let [fixed, start] = handles(win, axis);
                win.simulate_mouse_move(start, cx);
                win.render_frame(cx);
                let line = win.find("divider-line").bounds();
                assert!(line.contains(&start) && line.contains(&fixed));
                frames.push((capture(win, false), 850));
                win.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position: start,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                frames.push((
                    capture(win, true),
                    itinavis_files_ui::CONTEXT_HOLD.as_millis() as u16,
                ));
                (fixed, start)
            })
            .unwrap();
        cx.background_executor()
            .timer(itinavis_files_ui::CONTEXT_HOLD + Duration::from_millis(100))
            .await;
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let segment = win.find("divider-segment").bounds();
            assert!(segment.contains(&start) && !segment.contains(&fixed));
            assert!(win.try_find("divider-line").is_none());
            let held = capture(win, true);
            if axis == Axis::Rows {
                held.save(output.join(format!("workspace-{language}.png")))
                    .unwrap();
            }
            frames.push((held, 530));
            // Move the lower column divider, then the right row divider.
            // On the return stroke release just inside the snap distance.
            let delta = match axis {
                Axis::Columns => point(px(-90.), px(0.)),
                Axis::Rows => point(px(0.), px(74.)),
            };
            let mut position = start;
            for i in 1i32..=24 {
                let t = (12 - (i - 12).abs()) as f32 / 12.;
                position = start + delta * (t * t * (3. - 2. * t)).max(0.04);
                win.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        pressed_button: Some(MouseButton::Left),
                        position,
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
                let [stationary, moving] = handles(win, axis);
                assert_eq!(stationary, fixed);
                if i == 12 {
                    assert!((moving.x - position.x).abs() <= px(1.));
                    assert!((moving.y - position.y).abs() <= px(1.));
                    capture(win, true)
                        .save(output.join(format!("resize-{axis:?}-{language}.png")))
                        .unwrap();
                }
                frames.push((capture(win, true), if i == 12 { 1050 } else { 42 }));
            }
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.render_frame(cx);
            assert_eq!(handles(win, axis), [fixed, start]);
            frames.push((capture(win, false), 650));
        })
        .unwrap();
    }
    super::animation::animate(
        &output.join(format!("workspace-demo-{language}.png")),
        &frames,
    );
}

// Use actual pane edges. A divider can be split into two handles during the drag.
fn handles(win: &Window, axis: Axis) -> [Point<Pixels>; 2] {
    let [tl, tr, bl, br] = [0usize, 1, 2, 3].map(|id| win.find(("pane", id)).bounds());
    match axis {
        Axis::Columns => {
            [(tl, tr), (bl, br)].map(|(l, r)| point((l.right() + r.left()) / 2., l.center().y))
        }
        Axis::Rows => {
            [(tl, bl), (tr, br)].map(|(t, b)| point(t.center().x, (t.bottom() + b.top()) / 2.))
        }
    }
}

// Hidden D3D11 frames omit the system pointer. Mark the recorded mouse position
// with a resize arrow and a ring while the left button is down.
fn resize_cursor(axis: Axis) -> (image::RgbaImage, image::RgbaImage) {
    use gpui_kit::{DevicePixels, SvgRenderer, SvgSize};
    let svg = SvgRenderer::new(Arc::new(crate::icons::Icons));
    let render = |radius| {
        let data = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="36" height="36">
            <circle cx="18" cy="18" r="{radius}" fill="black" stroke="white" stroke-width="2"/>
            <path d="M9 18H27 M14 13L9 18L14 23 M22 13L27 18L22 23" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>
        </svg>"#
        );
        let parsed = svg.parse_svg(data.as_bytes()).unwrap();
        let pixels = size(DevicePixels(36), DevicePixels(36));
        let icon = svg.render_parsed(&parsed, SvgSize::Size(pixels)).unwrap();
        let image = image::RgbaImage::from_raw(36, 36, icon.as_bytes(0).unwrap().to_vec()).unwrap();
        if axis == Axis::Rows {
            image::imageops::rotate90(&image)
        } else {
            image
        }
    };
    (render(13), render(16))
}
