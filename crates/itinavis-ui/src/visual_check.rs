//! Manual Windows checks. The snapshot test reads a hidden D3D11 target.
//! The input test opens one visible sample window and lets Windows paint it.
mod animation;
mod browser;
mod delete;
mod editor;
mod fonts;
mod grid;
mod guide;
mod input;
mod recipients;
mod search;
mod sidebar;
mod strip;
use crate::{Settings, Workspace, bind_keys, settings::Appearance};
use gpui_kit::{
    AppContext, Bounds, WindowBounds, WindowOptions, application, assets, point, px, size,
    test::TestWindowExt,
};
use itinavis::Axis;
use itinavis_files::{Entry, FileSource, Kind, Location};
use std::{
    io::{self, Read},
    path::Path,
    sync::{Arc, mpsc},
    time::{Duration, UNIX_EPOCH},
};

/// Keep all paths virtual. Remote panel semantics suppress local drive discovery,
/// shell icons, pinned folders and directory watchers. There is no transport.
struct Examples;

impl FileSource for Examples {
    fn is_remote(&self) -> bool {
        true
    }

    fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
        let names = if path.starts_with("/Projects") {
            [
                "Assets",
                "Design",
                "Notes",
                "Tests",
                "CHANGELOG.md",
                "Cargo.toml",
                "README.md",
                "build.rs",
                "config.json",
                "index.html",
                "layout.rs",
                "main.rs",
                "palette.css",
                "report.pdf",
                "settings.toml",
                "test.py",
            ]
        } else if path.starts_with("/Assets") {
            [
                "Archive",
                "Photos",
                "Sources",
                "Templates",
                "Brief.pdf",
                "Budget.xlsx",
                "Cover.png",
                "Design.fig",
                "Docs.pdf",
                "Logo.svg",
                "Notes.md",
                "Palette.json",
                "Plan.xlsx",
                "Project.zip",
                "Slides.pdf",
                "Tasks.md",
            ]
        } else if path.starts_with("/Материалы") {
            [
                "Архив",
                "Исходники",
                "Фотографии",
                "Шаблоны",
                "Бриф.pdf",
                "Встреча.md",
                "График.xlsx",
                "Документация.pdf",
                "Каталог.zip",
                "Логотип.svg",
                "Макет.fig",
                "Обложка.png",
                "Палитра.json",
                "Презентация.pdf",
                "Смета.xlsx",
                "Требования.md",
            ]
        } else {
            [
                "Документация",
                "Изображения",
                "Прототипы",
                "Ресурсы",
                "CHANGELOG.md",
                "Cargo.toml",
                "README.md",
                "build.rs",
                "config.json",
                "index.html",
                "layout.rs",
                "main.rs",
                "palette.css",
                "settings.toml",
                "test.py",
                "Отчёт.pdf",
            ]
        };
        Ok(names
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let (kind, size) = if i < 4 {
                    (Kind::Folder, None)
                } else {
                    (Kind::File, Some(127 * (i as u64 + 2).pow(3)))
                };
                let mut item = Entry::posix(path.join(name), kind, size);
                item.metadata.permissions = Some(if i < 4 { 0o755 } else { 0o644 });
                item.metadata.uid = Some(1000);
                item.metadata.gid = Some(1000);
                item.metadata.modified =
                    Some(UNIX_EPOCH + Duration::from_secs(1_770_000_000 + i as u64 * 4317));
                item
            })
            .collect())
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[test]
#[ignore = "Manual D3D11 render check on a Windows desktop"]
fn neutral_theme_snapshots() {
    workspace_snapshots(Sample::Workspace);
}

#[test]
#[ignore = "Manual D3D11 check of the settings pages on a Windows desktop"]
fn plugin_settings_snapshots() {
    // Match the Windows executable's main stack. The larger test thread
    // otherwise hides stack overflows when rendering the plugin list.
    std::thread::Builder::new()
        .name("plugin-settings".into())
        .stack_size(1024 * 1024)
        .spawn(|| workspace_snapshots(Sample::Plugins))
        .unwrap()
        .join()
        .unwrap();
}

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn ssh_log_en() {
    workspace_snapshots(Sample::SshLog);
}

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn server_menu_en() {
    workspace_snapshots(Sample::Servers("en"));
}

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn server_menu_ru() {
    workspace_snapshots(Sample::Servers("ru"));
}

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn saved_commands_en() {
    workspace_snapshots(Sample::SavedCommands("en"));
}

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn saved_commands_ru() {
    workspace_snapshots(Sample::SavedCommands("ru"));
}

#[derive(Clone, Copy)]
enum Sample {
    Workspace,
    SshLog,
    Plugins,
    Editor(&'static str),
    Delete(&'static str),
    Search(&'static str),
    Sidebar(&'static str),
    Fonts(&'static str),
    Recipients(&'static str),
    Servers(&'static str),
    SavedCommands(&'static str),
}

fn server_samples(language: &str) {
    use crate::settings::{config_file, write_json};
    use serde_json::json;
    let servers = [
        ("Cloud/West", "Build"),
        ("Cloud/West", "Logs"),
        ("Cloud/East", "Build"),
        ("Cloud/East", "Database"),
    ];
    let profiles = servers
        .iter()
        .enumerate()
        .map(|(i, (group, name))| {
            json!({
                "group":group,"name":name,"id":i+11,"user":"dev","private_key":"",
                "host":format!("vm-{}.test",i+1),"port":22,"favorite":false,
                "prefs":{"font_size":20}
            })
        })
        .collect::<Vec<_>>();
    let groups = ["Cloud", "Cloud/West", "Cloud/East"];
    write_json(&config_file("ssh-profiles.json").unwrap(), &json!({
        "version":1,"profiles":profiles,"groups":groups,"defaults":{},"recent":[],"alphabetic":false
    })).unwrap();
    write_json(
        &config_file("ssh-profiles.tree.json").unwrap(),
        &json!({
            "expanded":groups,"alphabetic":false
        }),
    )
    .unwrap();
    write_json(
        &config_file("terminal-commands.json").unwrap(),
        &json!({
            "Git/Status": {
                "body": "git -C \"{{value}}\" status\ngit -C \"{{value}}\" diff --stat",
                "language": "bash",
                "prompt": if language == "ru" { "Путь к папке" } else { "Folder path" }
            },
            "Git/History":"git log",
            "System/Memory":"free -h"
        }),
    )
    .unwrap();
    write_json(
        &config_file("terminal-commands.pinned.json").unwrap(),
        &["Git/Status", "System/Memory"],
    )
    .unwrap();
}

fn workspace_snapshots(sample: Sample) {
    let (send, receive) = mpsc::channel::<Result<(), String>>();
    application().with_assets(crate::icons::Icons).run(move |cx| {
        gpui_kit::init(cx);
        crate::icons::init(cx);
        bind_keys(cx);
        cx.set_reduce_motion(true);
        // settings::config_file is a thread-local temporary profile under cfg(test).
        let mut settings = Settings::read();
        settings.language = match sample {
            Sample::SshLog => "en",
            Sample::Delete(language) | Sample::Editor(language) | Sample::Fonts(language) | Sample::Search(language) => language,
            Sample::Recipients(language) => {
                settings.command = true;
                language
            }
            Sample::Servers(language) | Sample::SavedCommands(language) | Sample::Sidebar(language) => {
                server_samples(language);
                settings.command = true;
                language
            }
            _ => "ru",
        };
        settings.appearance = Appearance::Light;
        settings.configured = true;
        settings.restore_layout = false;
        settings.show_tabs = true;
        settings.buttons = true;
        settings.save().unwrap();
        let options = WindowOptions {
            show: false,
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(1200.), px(720.)),
            ))),
            ..Default::default()
        };
        let english = settings.language == "en";
        let opened = gpui_kit::open_window(options, cx, move |win, cx| {
            let source = Arc::new(Examples);
            let folder = |path: &str| Location {
                source: source.clone(),
                path: path.into(),
            };
            // Secondary windows never restore the main layout or recovery queue.
            let root = if english {"/Projects/Editor"} else {"/Проекты/Редактор"};
            let initial = if matches!(sample, Sample::Delete(_)) {
                delete::folder()
            } else {
                folder(root)
            };
            let w = cx.new(|cx| Workspace::open_workspace(initial,true,win,cx));
            w.update(cx, |w, cx| {
                if matches!(sample, Sample::Sidebar(_)) {
                    w.add_sidebar_fixture(cx);
                    return;
                }
                if matches!(sample, Sample::Delete(_) | Sample::Search(_)) {return;}
                if matches!(sample, Sample::Recipients(_)) {
                    recipients::populate(w, win, cx);
                    return;
                }
                let right = w.split_leaf(0, Axis::Columns);
                w.ratios.insert(right, 0.54);
                w.add_files(right, folder("/Материалы/Дизайн"), win, cx);
                let left = if english {(0, "/Projects/Library","/Projects/Build")} else {(0, "/Проекты/Библиотека", "/Проекты/Сборка")};
                for (id, first, second) in [
                    left,
                    (right, "/Материалы/Шрифты", "/Материалы/Экспорт"),
                ] {
                    w.create_tab(id, Some(folder(second)), win, cx);
                    w.create_tab(id, Some(folder(first)), win, cx);
                    w.select_tab(id, win, cx);
                }
                // Exercise a live caption and path truncation without a connection.
                let active = w.groups[&right].active;
                let location = w.files[&active].pane.read(cx).folder().clone();
                w.files.get_mut(&active).unwrap().session =
                    Some(crate::remote::Live::for_test("Atlas", location));
                for (&id, slot) in &w.files {
                    let server = if id == active {
                        "Atlas"
                    } else if english {
                        "Demo"
                    } else {
                        "Демонстрация"
                    };
                    slot.pane
                        .update(cx, |p, cx| p.set_server_name(server.into(), cx));
                }
                w.select_tab(0, win, cx);
                if matches!(sample, Sample::SavedCommands(_)) {
                    let slot = w.files.get_mut(&0).unwrap();
                    let folder = slot.pane.read(cx).folder().clone();
                    slot.session = Some(crate::remote::Live::for_test("Demo", folder));
                }
            });
            w
        });
        cx.spawn(async move |cx| {
            let result = async {
                let (window, workspace) = opened.await.map_err(|e| e.to_string())?;
                // Hidden windows don't receive the initial Windows size
                // notification until a resize creates the D3D render target.
                let height = if matches!(sample, Sample::Servers(_) | Sample::SavedCommands(_) | Sample::Fonts(_)) { 1000. } else { 860. };
                cx.update_window(window, |_, win, _| win.resize(size(px(1400.), px(height))))
                    .map_err(|e| e.to_string())?;
                let mut ready = false;
                for _ in 0..100 {
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                    ready = cx.update(|cx| {
                        workspace
                            .read(cx)
                            .files
                            .values()
                            .all(|slot| slot.pane.read(cx).ready())
                    });
                    if ready {
                        break;
                    }
                }
                if !ready {
                    return Err("Sample folders did not finish loading".to_owned());
                }
                if matches!(sample, Sample::SshLog) {
                    cx.update_window(window, |_, win, cx| {
                        crate::terminal::ssh_log::sample_report(win, cx);
                    }).map_err(|e| e.to_string())?;
                    cx.background_executor().timer(Duration::from_millis(300)).await;
                    return cx.update_window(window, |_, win, cx| {
                        win.render_frame(cx);
                        assert!(win.find("ssh-log-highlight").visible());
                        assert!(win.find("save-ssh-report").visible());
                        let output = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/ssh-log-en.png");
                        use image::GenericImageView;
                        let bounds = win.within("dialog").find("surface").bounds();
                        let edge = |v: gpui_kit::Pixels| (f32::from(v) * win.scale_factor()).round() as u32;
                        win.render_to_image().map_err(|e| e.to_string())?
                            .view(edge(bounds.left()), edge(bounds.top()), edge(bounds.size.width), edge(bounds.size.height))
                            .to_image().save(output).map_err(|e| e.to_string())
                    }).map_err(|e| e.to_string())?;
                }
                if let Sample::Delete(language) = sample {
                    let output = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug");
                    return delete::check(cx, window, &output, language).await;
                }
                workspace.update(cx, |w, cx| {
                    w.update_pane(cx, |pane, cx| {
                        pane.step(6, cx);
                        pane.mark(cx);
                        pane.step(2, cx);
                        pane.mark(cx);
                        pane.step(2, cx);
                    });
                });
                let mut output = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
                if matches!(sample, Sample::Workspace | Sample::Plugins) {
                    output.push("debug");
                }
                if let Sample::Editor(language) = sample {
                    return editor::check(cx, window, &workspace, &output.join("debug"), language).await;
                }
                if let Sample::Search(language) = sample {
                    return search::check(cx, window, &workspace, &output.join("debug"), language).await;
                }
                if let Sample::Sidebar(language) = sample {
                    return sidebar::check(cx, window, &output.join("debug"), language).await;
                }
                if let Sample::Recipients(language) = sample {
                    return recipients::check(cx, window, &output.join("debug"), language).await;
                }
                if let Sample::Fonts(language) = sample {
                    return fonts::check(cx, window, &workspace, Some(&output.join("debug")), language).await;
                }
                if let Sample::Servers(language) | Sample::SavedCommands(language) = sample {
                    return server_snapshots(cx, window, &workspace, &output, language, matches!(sample, Sample::SavedCommands(_))).await;
                }
                if matches!(sample, Sample::Plugins) {
                    cx.update_window(window, |_, win, cx| {
                        workspace.update(cx, |w, cx| {
                            let view = serde_json::from_str(
                                r#"{"visible":true,"pinned":true,"commands_visible":true,"commands_pinned":true}"#,
                            ).unwrap();
                            w.restore_servers(view, false, win, cx);
                        });
                        win.render_frame(cx);
                    }).map_err(|e| e.to_string())?;
                    cx.background_executor().timer(Duration::from_millis(220)).await;
                    cx.update_window(window, |_, win, cx| {
                        win.render_frame(cx);
                        win.render_to_image()
                            .map_err(|e| e.to_string())?
                            .save(output.join("sidebar-light.png"))
                            .map_err(|e| e.to_string())?;
                        workspace.update(cx, |w, cx| w.show_plugins(win, cx));
                        win.render_frame(cx);
                        Ok::<_, String>(())
                    })
                    .map_err(|e| e.to_string())??;
                    for (mode, file) in [
                        (Appearance::Light, "plugins-light.png"),
                        (Appearance::Dark, "plugins-dark.png"),
                    ] {
                        cx.update_window(window, |_, win, cx| {
                            mode.apply(win, cx);
                            win.render_frame(cx);
                        })
                        .map_err(|e| e.to_string())?;
                        for _ in 0..5 {
                            cx.background_executor()
                                .timer(Duration::from_millis(60))
                                .await;
                            cx.update_window(window, |_, win, cx| win.render_frame(cx))
                                .map_err(|e| e.to_string())?;
                        }
                        cx.update_window(window, |_, win, cx| {
                            for (id, name) in [
                                ("settings.general", "general-"),
                                ("toolbar.title", "bars-"),
                                ("settings.sections.marking", "mouse-"),
                                ("columns.list", "columns-"),
                                ("settings.sections.files", "viewer-"),
                                ("settings.sections.terminal", "terminal-"),
                            ] {
                                win.click(id, cx);
                                win.render_frame(cx);
                                win.render_to_image()
                                    .map_err(|e| e.to_string())?
                                    .save(output.join(file.replace("plugins-", name)))
                                    .map_err(|e| e.to_string())?;
                            }
                            win.click("plugins.status", cx);
                            win.render_frame(cx);
                            assert!(win.find("plugins-page").visible());
                            assert!(win.find("plugins.builtins").visible());
                            win.render_to_image()
                                .map_err(|e| e.to_string())?
                                .save(output.join(file))
                                .map_err(|e| e.to_string())?;
                            if win.try_find("settings-toggle-plugins").is_some() {
                                win.click("settings-toggle-plugins", cx);
                                win.render_frame(cx);
                            }
                            if let Some(child) = itinavis_plugins::registry().entries().iter()
                                .map(|entry| gpui_kit::SharedString::from(format!("settings-plugin-{}", entry.id)))
                                .find(|id| win.try_find(id.clone()).is_some_and(|item| item.visible()))
                            {
                                win.click(child, cx);
                                win.render_frame(cx);
                                assert!(win.find("plugin-options-page").visible());
                                win.render_to_image()
                                    .map_err(|e| e.to_string())?
                                    .save(output.join(file.replace("plugins-", "options-")))
                                    .map_err(|e| e.to_string())?;
                                win.click("plugins-back", cx);
                                win.render_frame(cx);
                            }
                            // Restore the collapsed tree before testing the next theme.
                            if win.try_find("settings-toggle-plugins").is_some() {
                                win.click("settings-toggle-plugins", cx);
                                win.render_frame(cx);
                            }
                            Ok::<_, String>(())
                        })
                        .map_err(|e| e.to_string())??;
                    }
                    return Ok(());
                }
                for (mode, file) in [
                    (Appearance::Light, "workspace-light.png"),
                    (Appearance::Dark, "workspace-dark.png"),
                ] {
                    cx.update_window(window, |_, win, cx| {
                        workspace.update(cx, |w, cx| {
                            w.settings.appearance = mode;
                            mode.apply(win, cx);
                            cx.notify();
                        });
                        win.render_frame(cx);
                    })
                    .map_err(|e| e.to_string())?;
                    // The procedural texture and SVG icons load asynchronously.
                    let mut rendered = false;
                    for _ in 0..100 {
                        cx.background_executor()
                            .timer(Duration::from_millis(60))
                            .await;
                        rendered = cx
                            .update_window(window, |_, win, cx| {
                                win.render_frame(cx);
                                win.find_all("workspace-aura").len() == 1
                            })
                            .map_err(|e| e.to_string())?;
                        if rendered {
                            break;
                        }
                    }
                    if !rendered {
                        return Err("Both file backgrounds must be ready".into());
                    }
                    let frame = cx
                        .update_window(window, |_, win, cx| {
                            win.render_frame(cx);
                            win.render_to_image()
                        })
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?;
                    if frame.width() < 1100 || frame.height() < 600 {
                        return Err(format!("Missing render target {:?}", frame.dimensions()));
                    }
                    frame.save(output.join(file)).map_err(|e| e.to_string())?;
                    for grab in [0.08, 0.5, 0.8] {
                        let drag = cx
                            .update_window(window, |_, win, cx| {
                                use gpui_kit::{
                                    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
                                    PlatformInput,
                                };
                                let tab = win.find(("tab", 0usize)).bounds();
                                let source =
                                    point(tab.left() + tab.size.width * grab, tab.center().y);
                                let button = MouseButton::Left;
                                win.simulate_mouse_move(source, cx);
                                win.render_frame(cx);
                                win.dispatch_event(
                                    PlatformInput::MouseDown(MouseDownEvent {
                                        button,
                                        position: source,
                                        click_count: 1,
                                        ..Default::default()
                                    }),
                                    cx,
                                );
                                let position = point(px(1000.), px(365.));
                                for position in
                                    [point(source.x + px(12.), source.y), position, position]
                                {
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
                                assert!(cx.has_active_drag());
                                let title = win.find("tab-drag-title").bounds();
                                assert!(title.contains(&position), "{title:?} at {position:?}");
                                assert!(title.size.width >= tab.size.width - px(1.));
                                assert!(win.find(("floating-tab", 0usize)).visible());
                                let image = win.render_to_image();
                                // At the lower right the nearest caption edge must
                                // follow the pointer, independent of the grab point.
                                let corner = point(
                                    win.viewport_size().width - px(8.),
                                    win.viewport_size().height - px(6.),
                                );
                                win.dispatch_event(
                                    PlatformInput::MouseMove(MouseMoveEvent {
                                        position: corner,
                                        pressed_button: Some(button),
                                        ..Default::default()
                                    }),
                                    cx,
                                );
                                win.render_frame(cx);
                                let title = win.find("tab-drag-title").bounds();
                                assert!(
                                    (title.right() - corner.x).abs() <= px(9.),
                                    "{title:?} at {corner:?}"
                                );
                                assert!((title.bottom() - corner.y).abs() <= px(16.));
                                cx.stop_active_drag(win);
                                win.dispatch_event(
                                    PlatformInput::MouseUp(MouseUpEvent {
                                        button,
                                        position,
                                        click_count: 1,
                                        ..Default::default()
                                    }),
                                    cx,
                                );
                                win.simulate_mouse_move(point(px(0.), px(0.)), cx);
                                win.render_frame(cx);
                                image
                            })
                            .map_err(|e| e.to_string())?
                            .map_err(|e| e.to_string())?;
                        if grab > 0.7 {
                            drag.save(output.join(file.replace(".png", "-drag.png")))
                                .map_err(|e| e.to_string())?;
                        }
                    }
                    cx.update_window(window, |_, win, cx| {
                        strip::check(&workspace, win, cx, &output, file)
                    })
                    .map_err(|e| e.to_string())??;
                }
                // Change only one pane. Its explicit color covers the shared
                // texture without affecting the other pane.
                let (left, right) = cx.update(|cx| {
                    let w = workspace.read(cx);
                    (w.files[&0].pane.clone(), w.layout.panes()[1])
                });
                let custom = 0x202426;
                let original = left.update(cx, |pane, cx| {
                    let saved = pane.columns().clone();
                    let mut colors = saved.clone();
                    colors.dark.background = Some(custom);
                    pane.set_columns(colors, cx);
                    saved
                });
                cx.update_window(window, |_, win, cx| {
                    win.render_frame(cx);
                    assert_eq!(win.find_all("workspace-aura").len(), 1);
                    assert_eq!(
                        win.find("workspace-aura").bounds().size,
                        win.viewport_size()
                    );
                    let center = win
                        .find(("body", 0usize))
                        .bounds()
                        .scale(win.scale_factor())
                        .center();
                    assert!(
                        win.painted_quads()
                            .iter()
                            .any(|q| q.bounds.contains(&center)
                                && q.background.as_solid() == Some(gpui_kit::rgb(custom).into()))
                    );
                })
                .map_err(|e| e.to_string())?;
                left.update(cx, |pane, cx| pane.set_columns(original, cx));
                // Recreate the split at a non-default ratio. Each newly sized
                // pane must keep its columns aligned with its own heading.
                workspace.update(cx, |w, cx| {
                    w.ratios.insert(right, 0.52);
                    w.layout_epoch += 1;
                    cx.notify();
                });
                for _ in 0..100 {
                    cx.background_executor()
                        .timer(Duration::from_millis(60))
                        .await;
                    let ready = cx
                        .update_window(window, |_, win, cx| {
                            win.render_frame(cx);
                            if win.find_all("workspace-aura").len() != 1 {
                                return false;
                            }
                            let width = |id| win.find(("body", id)).bounds().size.width;
                            assert!(width(0) > width(right) + px(12.));
                            for group in [0, right] {
                                let body = win.within(("body", group));
                                let header = body.find(("column", 0usize)).bounds();
                                let cells = body.find_all(("field-value", 0usize));
                                assert!(!cells.is_empty());
                                for cell in cells {
                                    assert_eq!(cell.bounds().left(), header.left());
                                    assert_eq!(cell.bounds().right(), header.right());
                                }
                            }
                            true
                        })
                        .map_err(|e| e.to_string())?;
                    if ready {
                        println!("Verified a custom background and two resized panels");
                        return Ok(());
                    }
                }
                Err("Background did not return after restoring the standard color".to_string())
            }
            .await;
            let _ = send.send(result);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    receive
        .try_recv()
        .expect("renderer exited unexpectedly")
        .unwrap();
}

fn dialog_snapshot(
    win: &mut gpui_kit::Window,
    output: &Path,
    name: &str,
    language: &str,
) -> Result<(), String> {
    use image::GenericImageView;
    let surface = win.within("dialog").find("surface").bounds();
    let image = win.render_to_image().map_err(|e| e.to_string())?;
    let scale = win.scale_factor();
    let edge = |value: gpui_kit::Pixels| (f32::from(value) * scale).round() as u32;
    let x = edge(surface.left()).saturating_sub(12);
    let y = edge(surface.top()).saturating_sub(12);
    let right = (edge(surface.right()) + 12).min(image.width());
    let bottom = (edge(surface.bottom()) + 12).min(image.height());
    image
        .view(x, y, right - x, bottom - y)
        .to_image()
        .save(output.join(format!("debug/{name}-{language}.png")))
        .map_err(|e| e.to_string())
}

// A simulated click skips the Windows caption check. Ask the real window
// whether a press at the button center would reach GPUI or start moving it.
fn check_connection_hit_targets(
    cx: &mut gpui_kit::AsyncApp,
    window: gpui_kit::AnyWindowHandle,
) -> Result<(), String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::{HTCLIENT, SendMessageW, WM_NCHITTEST},
    };
    for id in ["quick-connect", "quick-connect-options"] {
        let (hwnd, mut point) = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.hover(id, cx);
                let center = win.find(id).bounds().center();
                let scale = win.scale_factor();
                let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(win)
                    .map_err(|e| e.to_string())?
                    .as_raw()
                else {
                    return Err("Expected the test window to have an HWND".to_owned());
                };
                Ok((
                    handle.hwnd.get() as HWND,
                    POINT {
                        x: (f32::from(center.x) * scale).round() as i32,
                        y: (f32::from(center.y) * scale).round() as i32,
                    },
                ))
            })
            .map_err(|e| e.to_string())??;
        // SAFETY: the test owns this window on the current thread. Send the
        // synchronous query outside update_window so GPUI can handle it.
        let hit = unsafe {
            if ClientToScreen(hwnd, &mut point) == 0 {
                return Err(io::Error::last_os_error().to_string());
            }
            let coords = ((point.y as u16 as usize) << 16) | point.x as u16 as usize;
            SendMessageW(hwnd, WM_NCHITTEST, 0, coords as isize)
        };
        if hit != HTCLIENT as isize {
            return Err(format!(
                "{id} returned {hit} for WM_NCHITTEST, expected HTCLIENT"
            ));
        }
    }
    Ok(())
}

async fn server_snapshots(
    cx: &mut gpui_kit::AsyncApp,
    window: gpui_kit::AnyWindowHandle,
    workspace: &gpui_kit::Entity<Workspace>,
    output: &Path,
    language: &str,
    saved_commands: bool,
) -> Result<(), String> {
    if !saved_commands {
        use crate::menus::Item;
        use gpui_kit::component::WindowExt;
        cx.update_window(window, |_, win, cx| {
            if language == "ru" {
                Appearance::Dark.apply(win, cx);
            }
            workspace.update(cx, |w, cx| w.perform(Item::Import, win, cx));
        })
        .map_err(|e| e.to_string())?;
        cx.background_executor()
            .timer(Duration::from_millis(180))
            .await;
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if !win
                .try_find("import-ini")
                .is_some_and(|button| button.visible())
            {
                return Err("The import settings page requires the staged import plugin".to_owned());
            }
            assert!(
                win.find(("pref-action", Item::ImportXml as usize))
                    .visible()
            );
            assert!(win.find("import-sessions-toml").visible());
            win.render_to_image()
                .map_err(|e| e.to_string())?
                .save(output.join(format!("debug/import-settings-{language}.png")))
                .map_err(|e| e.to_string())?;
            win.close_dialog(cx);
            crate::settings::write_json(
                &crate::settings::config_file("login-accounts.json").unwrap(),
                &serde_json::json!([{"title":"Build","user":"dev","method":"Agent","key":"","reference":null}]),
            ).unwrap();
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
        check_connection_hit_targets(cx, window)?;
        for (item, name, control) in [
            (Item::SavedCredentials, "saved-credentials", "access-add"),
            (
                Item::MasterPassword,
                "master-password",
                "settings.backup.password.new",
            ),
            (
                Item::MasterPassword,
                "remove-master-password",
                "remove-settings-password",
            ),
            (Item::CreateSshKey, "create-ssh-key", "key-file-save"),
            (Item::Connect, "quick-connect", "quick-protocol"),
            (Item::Connect, "quick-stream", "stream.ending"),
            (Item::EnterHost, "enter-host", "enter-host-dialog"),
        ] {
            let protected = (name == "remove-master-password").then(|| {
                let profile = itinavis_config::Protection::for_settings(
                    &crate::settings::config_file("appearance").unwrap(),
                )
                .unwrap();
                profile
                    .change_password("", Some("sample password"))
                    .unwrap();
                profile
            });
            cx.update_window(window, |_, win, cx| {
                if item == Item::EnterHost {
                    win.click("quick-connect", cx);
                } else {
                    workspace.update(cx, |w, cx| {
                        if name == "quick-stream" {
                            w.connection_form_at(w.active, None, "telnets://vm-1.test", win, cx);
                        } else {
                            w.perform(item, win, cx);
                        }
                    });
                }
                win.render_frame(cx);
                if protected.is_some() {
                    win.click("remove-settings-password", cx);
                }
                if name == "quick-connect" {
                    win.click("ssh.host", cx);
                    win.input("vm-1.test", cx);
                    win.click("ssh.user", cx);
                    win.input("dev", cx);
                }
            })
            .map_err(|e| e.to_string())?;
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.find(control).visible());
                dialog_snapshot(win, output, name, language)?;
                win.close_dialog(cx);
                Ok::<_, String>(())
            })
            .map_err(|e| e.to_string())??;
            if let Some(profile) = protected {
                profile.change_password("sample password", None).unwrap();
            }
        }
    }
    cx.update_window(window, |_,win,cx|{
                        workspace.update(cx,|w,cx|{
                            let view=serde_json::from_str(r#"{"visible":true,"pinned":true,"width":23,"commands_visible":true,"commands_pinned":true}"#).unwrap();
                            w.restore_servers(view,false,win,cx);
                            cx.notify();
                        });
                        win.render_frame(cx);
                    }).map_err(|e|e.to_string())?;
    for _ in 0..50 {
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        if cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.try_find(("server", 13usize)).is_some()
                    && win.try_find("saved-command-System/Memory").is_some()
            })
            .map_err(|e| e.to_string())?
        {
            break;
        }
    }
    cx.update_window(window, |_, win, cx| {
        if language == "ru" {
            Appearance::Dark.apply(win, cx);
        }
        win.render_frame(cx);
        if !saved_commands {
            let original = win.scale_factor();
            for scale in [1., 1.25, 1.5, 2.] {
                win.set_scale_factor(scale);
                win.render_frame(cx);
                let edge = |value: gpui_kit::Pixels| (f32::from(value) * scale).round() as u32;
                for (id, name) in [
                    (11usize, "server-ssh"),
                    (12, "server-both"),
                    (13, "server-files"),
                ] {
                    use image::GenericImageView;
                    let rect = win.find(("server-ssh", id)).bounds();
                    let last = win.find(("server-files", id)).bounds();
                    let pos = win.find((name, id)).bounds().center();
                    win.simulate_mouse_move(pos, cx);
                    win.render_frame(cx);
                    win.render_frame(cx);
                    let shot = win.render_to_image().unwrap();
                    shot.view(
                        edge(rect.left()) - 4,
                        edge(rect.top()) - 4,
                        edge(last.right() - rect.left()) + 8,
                        edge(rect.size.height) + 8,
                    )
                    .to_image()
                    .save(output.join(format!(
                        "debug/buttons-{language}-{}-{id}.png",
                        (scale * 100.) as u32
                    )))
                    .unwrap();
                }
            }
            win.set_scale_factor(original);
            win.render_frame(cx);
            win.click("server-check-mode", cx);
            win.render_frame(cx);
            win.click(("check-server", 11usize), cx);
            win.click(("check-server", 12usize), cx);
            win.render_frame(cx);
            win.click("snippet.check-mode", cx);
            win.render_frame(cx);
            win.click("check-folder-Git", cx);
            win.simulate_mouse_move(point(px(0.), px(0.)), cx);
            win.render_frame(cx);
            let quick = win.find("server-quick").bounds();
            let options = win.find("server-quick-options").bounds();
            let cut = win.find("server-cut").bounds();
            assert!(quick.right() <= options.left() && options.right() <= cut.left());
            assert!((quick.center().y - cut.center().y).abs() <= px(1.));
            assert!(win.find("server-clear-selection").bounds().right() <= quick.left());
            for (top, lower) in [
                ("server-toggle-selection", "snippet.check-all"),
                ("server-select-all", "snippet.select-all"),
                ("server-clear-selection", "snippet.clear"),
                ("ssh-new", "snippet.new"),
                ("server.groups.new", "snippet.new-folder"),
                ("legacy-menu", "snippet.import"),
                ("server-refresh", "snippet-refresh"),
                ("server-manage", "snippet.more"),
                ("server-cut", "snippet.cut"),
                ("server-copy", "snippet.copy"),
                ("server-paste", "snippet.paste"),
                ("server-duplicate", "snippet.pin-marked"),
                ("server-batch", "snippet.edit"),
                ("server-remove-current", "snippet.delete-marked"),
                ("server-selection-count", "snippet.count"),
            ] {
                let a = win.find(top).bounds();
                let b = win.find(lower).bounds();
                assert!(
                    (a.left() - b.left()).abs() <= px(1.),
                    "{top}: {a:?}, {lower}: {b:?}"
                );
            }
            {
                use image::GenericImageView;
                let servers = win.find("server-list").bounds();
                let commands = win.find("library-panel").bounds();
                let edge = |v: gpui_kit::Pixels| (f32::from(v) * original).round() as u32;
                let image = win.render_to_image().unwrap();
                image
                    .view(
                        edge(servers.left()),
                        edge(servers.top()),
                        edge(servers.size.width),
                        edge(commands.bottom()) - edge(servers.top()),
                    )
                    .to_image()
                    .save(output.join(format!("debug/sidebar-selection-{language}.png")))
                    .unwrap();
            }
            win.right_click(("server-files", 12usize), cx);
            return;
        }
        win.click("saved-command-Git/Status", cx);
        win.render_frame(cx);
        win.click("snippet.toggle-preview", cx);
        win.render_frame(cx);
    })
    .map_err(|e| e.to_string())?;
    for _ in 0..5 {
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        cx.update_window(window, |_, win, cx| win.render_frame(cx))
            .map_err(|e| e.to_string())?;
    }
    cx.update_window(window, |_, win, _| {
        use image::GenericImageView;
        if saved_commands {
            let panel = win.find("library-panel").bounds();
            assert!(win.find("snippet.run").bounds().bottom() <= panel.bottom());
            assert_ne!(win.find("snippet.run").disabled(), Some(true));
            let scale = win.scale_factor();
            let edge = |value: gpui_kit::Pixels| (f32::from(value) * scale).round() as u32;
            return win
                .render_to_image()
                .map_err(|e| e.to_string())?
                .view(
                    edge(panel.left()),
                    edge(panel.top()),
                    edge(panel.size.width),
                    edge(panel.size.height),
                )
                .to_image()
                .save(output.join(format!("debug/saved-commands-{language}.png")))
                .map_err(|e| e.to_string());
        }
        let menu = win.find("popup-menu").bounds();
        let panel = win.find("server-list").bounds();
        let commands = win.find("saved-command-System/Memory").bounds();
        win.within("popup-menu")
            .find_by_label(&itinavis::label("server.actions.reset"));
        let image = win.render_to_image().map_err(|e| e.to_string())?;
        let scale = win.scale_factor();
        let edge = |value: gpui_kit::Pixels| (f32::from(value) * scale).round() as u32;
        let x = edge(panel.left());
        let y = edge(panel.top().min(menu.top()));
        let right = (edge(panel.right().max(menu.right())) + 14).min(image.width());
        let bottom = (edge(commands.bottom().max(menu.bottom())) + 24).min(image.height());
        image
            .view(x, y, right - x, bottom - y)
            .to_image()
            .save(output.join(format!("debug/server-menu-{language}.png")))
            .map_err(|e| e.to_string())
    })
    .map_err(|e| e.to_string())??;
    if saved_commands {
        cx.update_window(window, |_, win, cx| win.click("snippet.edit", cx))
            .map_err(|e| e.to_string())?;
        for _ in 0..5 {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            cx.update_window(window, |_, win, cx| win.render_frame(cx))
                .map_err(|e| e.to_string())?;
        }
        cx.update_window(window, |_, win, _| {
            assert!(win.find("snippet.language").visible());
            assert!(
                win.find("snippet.body").bounds().bottom()
                    <= win.find("snippet.prompt").bounds().top()
            );
            assert!(win.find("snippet.prompt").bounds().bottom() <= win.find("ok").bounds().top());
            dialog_snapshot(win, output, "command-editor", language)
        })
        .map_err(|e| e.to_string())??;
        cx.update_window(window, |_, win, cx| {
            win.click("cancel", cx);
            workspace.update(cx, |w, cx| {
                let owner = cx.weak_entity();
                let slot = w.files.get_mut(&w.active).unwrap();
                slot.shell = Some(cx.new(|cx| crate::terminal::Shell::for_visual_check(owner, cx)));
                slot.terminal_tab = true;
                cx.notify();
            });
        })
        .map_err(|e| e.to_string())?;
        for _ in 0..4 {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            cx.update_window(window, |_, win, cx| win.render_frame(cx))
                .map_err(|e| e.to_string())?;
        }
        cx.update_window(window, |_, win, _| {
            let servers = win.find("server-button").bounds();
            let commands = win.find("commands-library").bounds();
            assert!(servers.bottom() <= commands.top());
            let divider = win.find("pinned-commands-divider").bounds();
            assert!(win.find("pinned-command-System/Memory").bounds().right() < divider.left());
            assert!(divider.right() < win.find("search.files").bounds().left());
            assert_eq!(win.find("window-quick-preview").disabled(), Some(true));
            win.render_to_image()
                .map_err(|e| e.to_string())?
                .save(output.join(format!("debug/command-toolbar-{language}.png")))
                .map_err(|e| e.to_string())
        })
        .map_err(|e| e.to_string())??;
    } else {
        cx.update_window(window, |_, win, cx| {
            win.press("escape", cx);
            win.render_frame(cx);
        })
        .map_err(|e| e.to_string())?;
        cx.background_executor()
            .timer(Duration::from_millis(220))
            .await;
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("popup-menu").is_none());
            win.click("quick-connect-options", cx);
            win.render_frame(cx);
        })
        .map_err(|e| e.to_string())?;
        for _ in 0..5 {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            cx.update_window(window, |_, win, cx| win.render_frame(cx))
                .map_err(|e| e.to_string())?;
        }
        cx.update_window(window, |_, win, cx| {
            use image::GenericImageView;
            let menu = win.find("popup-menu").bounds();
            let button = win.find("quick-connect").bounds();
            let search = win.find("search.files").bounds();
            let arrow = win.find("quick-connect-options").bounds();
            assert!(button.right() <= arrow.left() && arrow.right() <= search.left());
            let image = win.render_to_image().map_err(|e| e.to_string())?;
            let scale = win.scale_factor();
            let edge = |value: gpui_kit::Pixels| (f32::from(value) * scale).round() as u32;
            let x = edge(button.left().min(menu.left())).saturating_sub(12);
            let y = edge(button.top()).saturating_sub(8);
            let right = (edge(search.right().max(menu.right())) + 12).min(image.width());
            let bottom = (edge(menu.bottom()) + 12).min(image.height());
            image
                .view(x, y, right - x, bottom - y)
                .to_image()
                .save(output.join(format!("debug/connection-menu-{language}.png")))
                .map_err(|e| e.to_string())?;
            win.press("escape", cx);
            win.render_frame(cx);
            Ok::<_, String>(())
        })
        .map_err(|e| e.to_string())??;
        cx.background_executor()
            .timer(Duration::from_millis(220))
            .await;
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("popup-menu").is_none());
            workspace.update(cx, |w, cx| {
                w.files.clear();
                w.reset_empty_window(win, cx);
                w.start_page = Some(Default::default());
                cx.notify();
            });
            win.render_frame(cx);
            win.render_frame(cx);
            let button = win.find("home-quick-connect").bounds();
            let input = win.find("enter-host").bounds();
            assert!(input.right() < button.left());
            assert!((button.center().y - input.center().y).abs() <= px(1.));
            assert!(button.bottom() < win.find("empty-ssh").bounds().top());
            assert!(win.try_find("empty-stream").is_none());
        })
        .map_err(|e| e.to_string())?;
        for name in ["home-host", "quick-error"] {
            if name == "quick-error" {
                cx.update_window(window, |_, win, cx| {
                    win.click("enter-host", cx);
                    win.input("dev@vm-1.test:70000", cx);
                    win.press("enter", cx);
                })
                .map_err(|e| e.to_string())?;
            }
            cx.update_window(window, |_, win, cx| {
                use image::GenericImageView;
                win.render_frame(cx);
                let scale = win.scale_factor();
                let edge = |value: gpui_kit::Pixels| (f32::from(value) * scale).round() as u32;
                if name == "quick-error" {
                    assert!(win.find("quick-home-error").visible());
                    assert_eq!(win.find("enter-host").value(), Some("dev@vm-1.test:70000"));
                }
                let top = win.find("empty-servers").bounds();
                let bottom = win.find("empty-ssh").bounds();
                let image = win.render_to_image().map_err(|e| e.to_string())?;
                image
                    .view(
                        edge(top.left()) - 8,
                        edge(top.top()) - 8,
                        edge(top.size.width) + 16,
                        edge(bottom.bottom() - top.top()) + 16,
                    )
                    .to_image()
                    .save(output.join(format!("debug/{name}-{language}.png")))
                    .map_err(|e| e.to_string())
            })
            .map_err(|e| e.to_string())??;
        }
    }
    Ok(())
}
