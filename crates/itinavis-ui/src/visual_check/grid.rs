//! Render the guide's held divider using the real Windows renderer and virtual folders.
use super::*;
use gpui_kit::{MouseButton, MouseDownEvent, PlatformInput, ScrollDelta};
use itinavis_files_ui::FileLayout;

#[test]
#[ignore = "Run alone on Windows with D3D11 to capture the English guide"]
fn workspace_grid_en() {
    snapshot("en");
}

#[test]
#[ignore = "Run alone on Windows with D3D11 to capture the Russian guide"]
fn workspace_grid_ru() {
    snapshot("ru");
}

fn snapshot(language: &'static str) {
    let (send, receive) = mpsc::channel();
    application().with_assets(assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
        cx.set_reduce_motion(true);
        let mut settings = Settings::read();
        settings.language = language;
        settings.configured = true;
        settings.restore_layout = false;
        settings.appearance = Appearance::Light;
        settings.show_tabs = true;
        settings.tab_bar.hide_single = false;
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
                    "/Projects/Build",
                    "/Projects/Tools",
                    "/Projects/Docs",
                    "/Projects/Samples",
                    "/Projects/Tests",
                ]
            } else {
                [
                    "/Проекты/Редактор",
                    "/Материалы/Дизайн",
                    "/Проекты/Библиотека",
                    "/Материалы/Графика",
                    "/Проекты/Сборка",
                    "/Проекты/Инструменты",
                    "/Проекты/Документы",
                    "/Проекты/Примеры",
                    "/Проекты/Тесты",
                ]
            };
            let folder = |id: usize| Location {
                source: Arc::new(Examples),
                path: paths[id].into(),
            };
            let workspace = cx.new(|cx| Workspace::open_workspace(folder(0), true, win, cx));
            workspace.update(cx, |w, cx| {
                for (id, axis) in [(0, Axis::Columns), (0, Axis::Rows), (1, Axis::Rows)] {
                    let pane = w.split_leaf(id, axis);
                    w.add_files(pane, folder(pane), win, cx);
                }
                for ix in 4..paths.len() {
                    w.create_tab(0, Some(folder(ix)), win, cx);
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
            cx.update_window(window, |_, win, _| win.resize(size(px(1400.), px(900.))))
                .unwrap();
            for _ in 0..50 {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                if cx
                    .update_window(window, |_, win, cx| {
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
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.scroll(
                    ("strip", 0usize),
                    ScrollDelta::Pixels(point(px(-40.), px(0.))),
                    cx,
                );
                win.render_frame(cx);
                let position = win.find(("divider", 3usize)).bounds().center();
                win.simulate_mouse_move(position, cx);
                win.render_frame(cx);
                let other = win.find(("divider", 2usize)).bounds().center();
                let line = win.find("divider-line").bounds();
                assert!(line.contains(&position) && line.contains(&other));
                win.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
            })
            .unwrap();
            cx.background_executor()
                .timer(itinavis_files_ui::CONTEXT_HOLD + Duration::from_millis(250))
                .await;
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let segment = win.find("divider-segment").bounds();
                let other = win.find(("divider", 2usize)).bounds().center();
                assert!(win.find("divider-segment").visible() && !segment.contains(&other));
                assert!(win.try_find("divider-line").is_none());
                let image = win.render_to_image().unwrap();
                let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("../../target/debug/workspace-{language}.png"));
                image.save(path).unwrap();
                win.remove_window();
            })
            .unwrap();
            send.send(()).unwrap();
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    receive.try_recv().unwrap();
}
