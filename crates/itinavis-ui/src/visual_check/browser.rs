//! Hidden D3D11 snapshots of one local file pane with synthetic data.
use super::*;
use itinavis_files::drives::{Drive, DriveKind, Space};
use itinavis_files_ui::{FileDesign, FileLayout, FilePane};

struct Magazine;

impl FileSource for Magazine {
    fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
        if path.components().count() > 5 {
            return Ok(vec![Entry::posix(
                path.join("Север.tif"),
                Kind::File,
                Some(8_716_023),
            )]);
        }
        let rows = [
            ("Иллюстрации", None),
            ("Исходники", None),
            ("Макеты", None),
            ("Фотографии", None),
            ("Анонс.mp4", Some(37_631_004)),
            ("Бюджет.xlsx", Some(45_291)),
            ("Заметки редактора.md", Some(8_347)),
            ("Карта маршрута.svg", Some(206_217)),
            ("Медиакит.pdf", Some(2_825_135)),
            ("Обложка.jpg", Some(4_072_897)),
            ("Палитра.json", Some(1_397)),
            ("План выпуска.docx", Some(18_716)),
            ("Подкаст.mp3", Some(10_023_518)),
            ("Публикации.csv", Some(4_317)),
            ("Север · декабрь.pdf", Some(13_256_408)),
            ("Файлы для печати.zip", Some(186_922_351)),
        ];
        Ok(rows
            .into_iter()
            .enumerate()
            .map(|(i, (name, bytes))| {
                let kind = if bytes.is_some() {
                    Kind::File
                } else {
                    Kind::Folder
                };
                let mut item = Entry::posix(path.join(name), kind, bytes);
                item.metadata.attributes = Some(if kind == Kind::Folder { 0x10 } else { 0x20 });
                let offset = (i as u64 * 73_103) % 791_731;
                item.metadata.modified =
                    Some(UNIX_EPOCH + Duration::from_secs(1_797_000_000 + offset));
                item
            })
            .collect())
    }

    fn is_link(&self, _: &Path) -> io::Result<bool> {
        Ok(false)
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        if path.ends_with("Палитра.json") {
            let text = r##"{
  "name": "Полярный день",
  "colors": [
    { "name": "Снег", "hex": "#EFF2F8" },
    { "name": "Лёд", "hex": "#BCDADF" },
    { "name": "Лес", "hex": "#31665B" },
    { "name": "Северное море", "hex": "#1E3B58" }
  ]
}"##;
            return Ok(Box::new(io::Cursor::new(text.as_bytes())));
        }
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn places(cx: &mut gpui_kit::App) -> gpui_kit::AnyEntity {
    let drives = [
        (r"C:\", "Система", DriveKind::Local, 512u64, 189u64),
        (r"D:\", "Проекты", DriveKind::Local, 1024, 463),
        (r"E:\", "Архив", DriveKind::Removable, 256, 96),
    ]
    .into_iter()
    .map(|(root, label, kind, total, available)| {
        let mut drive = Drive::new(root, kind);
        drive.label = label.into();
        drive.space = Some(Space {
            total: total << 30,
            available: available << 30,
        });
        drive
    })
    .collect();
    let places = [
        ("places.home", r"C:\Студия"),
        ("places.desktop", r"C:\Студия\Рабочий стол"),
        ("places.downloads", r"C:\Студия\Загрузки"),
        ("places.documents", r"C:\Студия\Документы"),
        ("places.pictures", r"C:\Студия\Изображения"),
        ("places.music", r"C:\Студия\Музыка"),
        ("places.video", r"C:\Студия\Видео"),
    ]
    .into_iter()
    .map(|(key, path)| (key, path.into()))
    .collect();
    FilePane::sample_places(
        drives,
        places,
        vec![r"D:\Редакция".into(), r"D:\Фотобанк".into()],
        cx,
    )
}

#[test]
#[ignore = "Run alone on a Windows desktop with D3D11"]
fn browser_design_snapshots() {
    let (send, receive) = mpsc::channel::<Result<(), String>>();
    application().with_assets(assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
        cx.set_reduce_motion(true);
        let mut settings = Settings::read();
        settings.language = "ru";
        settings.appearance = Appearance::Light;
        settings.configured = true;
        settings.restore_layout = false;
        settings.options.design = FileDesign::Explorer;
        settings.save().unwrap();
        let options = WindowOptions {
            show: false,
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(1000.), px(680.)),
            ))),
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, |win, cx| {
            let _catalog = places(cx);
            let folder = |path: &str| Location {
                source: Arc::new(Magazine),
                path: path.into(),
            };
            let issue = folder(r"D:\Редакция\Журнал Север\Декабрь");
            let workspace = cx.new(|cx| Workspace::open_workspace(issue, true, win, cx));
            workspace.update(cx, |w, cx| {
                w.create_tab(0, Some(folder(r"D:\Фотобанк")), win, cx);
                w.create_tab(0, Some(folder(r"D:\Редакция\Шаблоны")), win, cx);
                w.select_tab(0, win, cx);
            });
            workspace
        });
        cx.spawn(async move |cx| {
            let result = async {
                let (window, workspace) = opened.await.map_err(|e| e.to_string())?;
                cx.update_window(window, |_, win, _| win.resize(size(px(1160.), px(740.))))
                    .map_err(|e| e.to_string())?;
                for _ in 0..100 {
                    if cx.update(|cx| workspace.read(cx).active_pane(cx).ready()) {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                }
                workspace.update(cx, |w, cx| {
                    w.update_pane(cx, |pane, cx| pane.step(8, cx));
                });
                let output =
                    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/browser-design");
                std::fs::create_dir_all(&output).map_err(|e| e.to_string())?;
                for (theme, shade) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
                    for (design, name, toolbar) in [
                        (FileDesign::Classic, "classic", "current-path"),
                        (FileDesign::Explorer, "explorer", "explorer-toolbar"),
                        (FileDesign::Places, "places", "places-toolbar"),
                        (FileDesign::Finder, "finder", "finder-toolbar"),
                    ] {
                        cx.update_window(window, |_, win, cx| {
                            workspace.update(cx, |w, cx| {
                                w.settings.appearance = theme;
                                theme.apply(win, cx);
                                w.update_pane(cx, |pane, cx| pane.set_design(Some(design), cx));
                                cx.notify();
                            });
                            win.render_frame(cx);
                        })
                        .map_err(|e| e.to_string())?;
                        let mut ready = false;
                        for _ in 0..100 {
                            cx.background_executor()
                                .timer(Duration::from_millis(60))
                                .await;
                            ready = cx
                                .update_window(window, |_, win, cx| {
                                    win.render_frame(cx);
                                    let pane = workspace.read(cx).active_pane(cx);
                                    let rows = win.find_all(("field-value", 0usize));
                                    pane.ready()
                                        && pane.current().is_some()
                                        && rows.len() >= 10
                                        && win.find_all("system-folder-icon").len() >= 4
                                        && win.find_all("system-file-icon").len() >= 5
                                        && ["workspace-aura", toolbar].into_iter().all(|id| {
                                            win.try_find(id).is_some_and(|el| el.visible())
                                        })
                                        && (design == FileDesign::Classic
                                            || ["file-places", "places.home"].into_iter().all(
                                                |id| {
                                                    win.try_find(id).is_some_and(|el| el.visible())
                                                },
                                            ))
                                })
                                .map_err(|e| e.to_string())?;
                            if ready {
                                break;
                            }
                        }
                        if !ready {
                            return Err(format!("Incomplete {name} {shade} layout"));
                        }
                        let frame = cx
                            .update_window(window, |_, win, cx| {
                                win.render_frame(cx);
                                win.render_to_image()
                            })
                            .map_err(|e| e.to_string())?
                            .map_err(|e| e.to_string())?;
                        if frame.width() < 1000 || frame.height() < 600 {
                            return Err(format!("Missing render target {:?}", frame.dimensions()));
                        }
                        frame
                            .save(output.join(format!("{name}-{shade}.png")))
                            .map_err(|e| e.to_string())?;
                    }
                }
                for (name, marker) in [
                    ("icons", "finder-toolbar"),
                    ("gallery", "gallery-strip"),
                    ("search", "search-go"),
                    ("space", "space-map"),
                ] {
                    cx.update_window(window, |_, win, cx| {
                        win.render_frame(cx);
                        workspace.update(cx, |w, cx| {
                            match name {
                                "icons" => w.update_pane(cx, |pane, cx| {
                                    pane.set_layout(FileLayout::LargeIcons, cx);
                                }),
                                "gallery" => w.update_pane(cx, |pane, cx| {
                                    pane.step(3, cx);
                                    pane.set_layout(FileLayout::Gallery, cx);
                                }),
                                "search" => {
                                    w.update_pane(cx, |pane, cx| {
                                        pane.set_layout(FileLayout::List, cx)
                                    });
                                    w.perform(crate::menus::Item::Search, win, cx);
                                }
                                _ => w.perform(crate::menus::Item::Map, win, cx),
                            }
                            cx.notify();
                        });
                    })
                    .map_err(|e| e.to_string())?;
                    cx.background_executor()
                        .timer(Duration::from_millis(300))
                        .await;
                    cx.update_window(window, |_, win, cx| {
                        win.render_frame(cx);
                        if name == "space" {
                            win.click("activity.current", cx);
                        } else if name == "search" {
                            win.input("*.pdf", cx);
                            win.click("search-go", cx);
                        }
                    })
                    .map_err(|e| e.to_string())?;
                    cx.background_executor()
                        .timer(Duration::from_millis(340))
                        .await;
                    let frame = cx
                        .update_window(window, |_, win, cx| {
                            win.render_frame(cx);
                            assert!(win.find(marker).visible(), "{name}");
                            if name == "icons" || name == "gallery" {
                                assert!(win.try_find("parent-row").is_none(), "{name}");
                                assert!(!win.find_all("system-folder-icon").is_empty(), "{name}");
                                assert!(!win.find_all("system-file-icon").is_empty(), "{name}");
                            }
                            win.render_to_image()
                        })
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?;
                    frame
                        .save(output.join(format!("{name}.png")))
                        .map_err(|e| e.to_string())?;
                    if matches!(name, "search" | "space") {
                        // These tools open their own tabs. Wait for the return
                        // to the source before reusing the three sample folders.
                        let tool = cx.update(|cx| workspace.read(cx).active);
                        cx.update_window(window, |_, win, cx| win.click("job-hide", cx))
                            .map_err(|e| e.to_string())?;
                        for _ in 0..50 {
                            cx.background_executor()
                                .timer(Duration::from_millis(20))
                                .await;
                            if cx.update(|cx| workspace.read(cx).active == 0) {
                                break;
                            }
                        }
                        cx.update_window(window, |_, win, cx| {
                            assert_eq!(workspace.read(cx).active, 0);
                            win.render_frame(cx);
                            win.click(("tab-close", tool), cx);
                        })
                        .map_err(|e| e.to_string())?;
                    }
                }
                // Mix a live file channel with restored profiles. No network or secrets.
                let saved = cx
                    .update_window(window, |_, win, cx| {
                        win.render_frame(cx);
                        workspace.update(cx, |w, cx| {
                            assert_eq!(w.groups[&0].tabs.len(), 3);
                            let files = w.groups[&0].tabs[1];
                            let folder =
                                crate::remote::channels::terminal_location().at("/docs".into());
                            w.add_files(files, folder.clone(), win, cx);
                            w.files.get_mut(&files).unwrap().session =
                                Some(crate::remote::Live::for_test("Atlas", folder));
                            let ssh = w.groups[&0].tabs[2];
                            for (name, storage) in [
                                ("Разработка", None),
                                ("Архив", Some("S3")),
                                ("Публикации", Some("FTPS")),
                            ] {
                                let id = if storage.is_none() {
                                    ssh
                                } else {
                                    w.create_tab(
                                        0,
                                        Some(crate::remote::channels::terminal_location()),
                                        win,
                                        cx,
                                    );
                                    w.active
                                };
                                w.files.get_mut(&id).unwrap().resume =
                                    Some(crate::tabs::Resume::Server {
                                        profile: Some(id as u64),
                                        terminal: storage.is_none(),
                                        files: storage.is_some(),
                                        folder: None,
                                        plugin: None,
                                        caption: Some(crate::remote::ProfileLabel {
                                            name: name.into(),
                                            storage,
                                            storage_plugin: None,
                                        }),
                                    });
                            }
                            w.select_tab(ssh, win, cx);
                            ssh
                        })
                    })
                    .map_err(|e| e.to_string())?;
                for (theme, shade) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
                    let frame = cx
                        .update_window(window, |_, win, cx| {
                            workspace.update(cx, |w, cx| {
                                w.settings.appearance = theme;
                                theme.apply(win, cx);
                                cx.notify();
                            });
                            win.render_frame(cx);
                            assert!(win.find(("snapshot-connect", saved)).visible());
                            for &id in &workspace.read(cx).groups[&0].tabs {
                                use gpui_kit::component::ActiveTheme;
                                let badge = win.find(("tab-status", id));
                                assert!(badge.visible());
                                let center = badge.bounds().scale(win.scale_factor()).center();
                                let ink = if workspace.read(cx).files[&id].resume.is_some() {
                                    cx.theme().danger
                                } else {
                                    cx.theme().success
                                };
                                let expected =
                                    ink.opacity(if cx.theme().is_dark() { 0.13 } else { 0.09 });
                                assert!(
                                    win.painted_quads()
                                        .iter()
                                        .any(|q| q.bounds.contains(&center)
                                            && q.background.as_solid() == Some(expected)),
                                    "{id} in {shade}"
                                );
                            }
                            win.render_to_image()
                        })
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?;
                    frame
                        .save(output.join(format!("restored-{shade}.png")))
                        .map_err(|e| e.to_string())?;
                }
                Ok(())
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
