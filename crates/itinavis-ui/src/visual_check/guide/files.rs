//! Record real operations in a disposable local workspace, without exposing user paths.
use super::*;

#[test]
#[ignore = "Use testing/docker/Test-Guide.ps1 on Windows with the analysis plugin"]
fn files_en() {
    local_examples("en");
}

#[test]
#[ignore = "Use testing/docker/Test-Guide.ps1 on Windows with the analysis plugin"]
fn files_ru() {
    local_examples("ru");
}

fn local_examples(lang: &'static str) {
    let output = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug/guide")
        .join(lang);
    fs::create_dir_all(&output).unwrap();
    let scratch = tempfile::tempdir_in(&output).unwrap();
    let original = env::current_dir().unwrap();
    env::set_current_dir(scratch.path()).unwrap();
    for dir in ["Photos", "Outbox", "Published", "Studio", "Reports"] {
        fs::create_dir(dir).unwrap();
    }
    let report = if lang == "ru" { "отчёт" } else { "report" };
    for extension in ["txt", "txt.bak"] {
        fs::write(format!("Reports/{report}.{extension}"), "item42\n").unwrap();
    }
    for i in 1..=6 {
        fs::write(format!("Photos/DSCF{0:04}.jpg", 294 + i), [i as u8; 1024]).unwrap();
    }
    for name in ["assets.zip", "photos.zip", "website.zip"] {
        fs::File::create(Path::new("Outbox").join(name))
            .unwrap()
            .set_len(4 * 1024 * 1024)
            .unwrap();
    }
    for (name, mib) in [
        ("Video/Originals/Sunrise.mov", 42),
        ("Video/Originals/Coast.mov", 31),
        ("Video/Exports/Trailer.mp4", 28),
        ("Video/Exports/Review.mp4", 12),
        ("Video/Audio/Intro.wav", 9),
        ("Video/Audio/Outro.wav", 6),
        ("Photos/Cover.psd", 32),
        ("Photos/Banner.psd", 22),
        ("Photos/Poster.jpg", 7),
        ("Archive/Brand.zip", 31),
        ("Archive/Kit.zip", 12),
        ("Docs/Brief.pdf", 11),
        ("Docs/Notes.pdf", 6),
        ("Docs/Plan.pdf", 3),
    ] {
        let path = Path::new("Studio").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(path)
            .unwrap()
            .set_len(mib * 1024 * 1024)
            .unwrap();
    }
    let (send, receive) = mpsc::channel();
    application()
        .with_assets(crate::icons::Icons)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::icons::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            cx.set_quit_mode(gpui_kit::QuitMode::Explicit);
            let mut settings = Settings::read();
            settings.language = lang;
            settings.configured = true;
            settings.restore_layout = false;
            settings.appearance = Appearance::Dark;
            settings.show_tabs = true;
            settings.tab_bar.hide_single = false;
            settings.edit_panes(None, |pane| pane.drive_bar = false);
            settings.serial = true;
            settings.transfer.rate_kib = 256;
            settings.save().unwrap();
            cx.spawn(async move |cx| {
                for scene in ["Reports", "Photos", "Studio", "Outbox"] {
                    let open = cx.update(|cx| {
                        let opts = WindowOptions {
                            show: false,
                            focus: false,
                            ..Default::default()
                        };
                        gpui_kit::open_window(opts, cx, move |win, cx| {
                            let folder = |name: &str| Location {
                                source: Arc::new(LocalFiles),
                                path: name.into(),
                            };
                            let w = cx
                                .new(|cx| Workspace::open_workspace(folder(scene), true, win, cx));
                            if scene == "Outbox" {
                                w.update(cx, |w, cx| {
                                    let right = w.split_leaf(0, Axis::Columns);
                                    w.add_files(right, folder("Published"), win, cx);
                                    w.select_tab(0, win, cx);
                                });
                            }
                            w
                        })
                    });
                    let (window, workspace) = open.await.unwrap();
                    let guide = Guide {
                        window,
                        workspace,
                        output: output.clone(),
                    };
                    match scene {
                        "Reports" => guide.file_search(cx).await,
                        "Photos" => guide.batch(cx, lang).await,
                        "Studio" => guide.space(cx).await,
                        _ => guide.transfers(cx).await,
                    }
                    cx.update_window(window, |_, win, _| win.remove_window())
                        .unwrap();
                }
                send.send(()).unwrap();
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    env::set_current_dir(original).unwrap();
    receive.try_recv().expect("local capture interrupted");
}

impl Guide {
    async fn file_search(&self, cx: &mut AsyncApp) {
        self.resize(cx, 1180., 940.).await;
        self.act(cx, |win, cx| win.click("search.files", cx));
        wait(cx, 200).await;
        self.act(cx, |win, cx| {
            win.click("search_mask", cx);
            win.input("*.txt", cx);
            win.click("search-go", cx);
        });
        wait(cx, 450).await;
        self.act(cx, |win, cx| {
            assert!(win.find(("search-result", 1usize)).visible());
            win.click("search-name-exact", cx);
            win.render_frame(cx);
            win.click("search-go", cx);
        });
        wait(cx, 450).await;
        self.act(cx, |win, _| {
            assert_eq!(win.find("search-name-exact").checked(), Some(true));
            assert!(
                win.find(("search-result", 0usize))
                    .label()
                    .unwrap()
                    .ends_with(".txt")
            );
            assert!(win.try_find(("search-result", 1usize)).is_none());
        });
        self.shot(cx, "file-search");
    }

    async fn batch(&self, cx: &mut AsyncApp, lang: &str) {
        self.resize(cx, 1120., 800.).await;
        for key in ["down", "ctrl-a", "ctrl-m"] {
            self.act(cx, |win, cx| win.press(key, cx));
            wait(cx, 200).await;
        }
        let title = if lang == "ru" {
            "Поездка"
        } else {
            "Trip"
        };
        self.shot(cx, "batch-open");
        self.act(cx, |win, cx| {
            assert_eq!(win.find("batch.mask.name").value(), Some("[N]"));
            win.input(&format!("{title}_[YMD]_[C]"), cx);
        });
        wait(cx, 330).await;
        self.shot(cx, "batch-preview");
        for (button, state) in [
            ("batch-run", "batch-renamed"),
            ("batch-undo", "batch-restored"),
        ] {
            self.act(cx, |win, cx| win.click(button, cx));
            wait(cx, 500).await;
            let files: Vec<_> = fs::read_dir("Photos")
                .unwrap()
                .map(|f| f.unwrap().file_name().to_string_lossy().to_string())
                .collect();
            assert_eq!(files.len(), 6);
            assert!(
                files
                    .iter()
                    .all(|f| f.starts_with(if button == "batch-run" { title } else { "DSCF" })),
                "{files:?}"
            );
            self.shot(cx, state);
        }
        for i in 1..=6 {
            assert_eq!(
                fs::read(format!("Photos/DSCF{0:04}.jpg", 294 + i)).unwrap(),
                [i as u8; 1024]
            );
        }
    }

    async fn space(&self, cx: &mut AsyncApp) {
        self.resize(cx, 1120., 800.).await;
        self.act(cx, |win, cx| win.press("ctrl-shift-s", cx));
        wait(cx, 220).await;
        self.act(cx, |win, cx| win.click("activity.current", cx));
        wait(cx, 850).await;
        self.act(cx, |win, _| {
            assert!(win.find("space-map").visible());
            assert!(
                win.find(("space-row", 0usize))
                    .label()
                    .unwrap()
                    .contains("Video")
            );
        });
        self.shot(cx, "space-root");
        self.act(cx, |win, cx| win.double_click(("space-row", 0usize), cx));
        wait(cx, 320).await;
        self.act(cx, |win, _| {
            assert!(
                win.find(("space-row", 0usize))
                    .label()
                    .unwrap()
                    .contains("Originals")
            )
        });
        self.shot(cx, "space-video");
        self.act(cx, |win, cx| win.double_click(("space-row", 0usize), cx));
        wait(cx, 320).await;
        self.act(cx, |win, _| {
            assert!(
                win.find(("space-row", 0usize))
                    .label()
                    .unwrap()
                    .contains("Sunrise.mov")
            );
        });
        self.shot(cx, "space-originals");
        for _ in 0..2 {
            self.act(cx, |win, cx| win.click("space-back", cx));
            wait(cx, 320).await;
        }
        self.act(cx, |win, _| {
            assert!(
                win.find(("space-row", 0usize))
                    .label()
                    .unwrap()
                    .contains("Video")
            )
        });
        self.shot(cx, "space-return");
    }

    async fn transfers(&self, cx: &mut AsyncApp) {
        self.resize(cx, 1060., 690.).await;
        let files = ["assets.zip", "photos.zip", "website.zip"];
        for file in files {
            self.act(cx, |win, cx| {
                win.clear_notifications(cx);
                win.click(Arc::<Path>::from(Path::new("Outbox").join(file)), cx);
                win.press("f5", cx);
            });
            wait(cx, 300).await;
            self.act(cx, |win, cx| {
                assert_eq!(win.find("tx-path").value(), Some("Published"));
                win.press("enter", cx);
            });
            wait(cx, 180).await;
        }
        self.act(cx, |win, cx| {
            win.clear_notifications(cx);
            if win.try_find("tx-rate-limit").is_none() {
                win.click("operations", cx);
            }
        });
        wait(cx, 280).await;
        self.shot(cx, "queue-start");
        let earlier = ("transfer.queue.earlier", 2usize);
        self.act(cx, |win, cx| win.click(earlier, cx));
        wait(cx, 120).await;
        self.act(cx, |win, _| {
            assert!(
                win.find(earlier).bounds().top()
                    < win.find(("transfer.queue.earlier", 1usize)).bounds().top()
            );
        });
        self.shot(cx, "queue-first");
        self.act(cx, |win, cx| win.click("tx-rate-limit", cx));
        wait(cx, 220).await;
        self.act(cx, |win, cx| {
            win.click("tx-kib-per-second", cx);
            win.press("secondary-a", cx);
            win.input("2048", cx);
        });
        self.shot(cx, "queue-limit");
        self.act(cx, |win, cx| win.click("ok", cx));
        wait(cx, 200).await;
        self.act(cx, |_, cx| {
            assert_eq!(self.workspace.read(cx).settings.transfer.rate_kib, 2048)
        });
        self.shot(cx, "queue-applied");
        for _ in 0..120 {
            if files
                .iter()
                .all(|f| Path::new("Published").join(f).is_file())
            {
                break;
            }
            wait(cx, 100).await;
        }
        for f in files {
            assert_eq!(
                fs::metadata(Path::new("Published").join(f)).unwrap().len(),
                4 * 1024 * 1024
            );
        }
    }
}
