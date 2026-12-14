use super::{Drive, DriveKind, FilePane, PaneOptions};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis_files::{Entry, FileSource, Kind, Location, drives::Space};
use std::{
    io::{self, Read},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
struct Source {
    connected: AtomicBool,
}

impl FileSource for Source {
    fn is_remote(&self) -> bool {
        true
    }

    fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
        if path.starts_with("/usb") && !self.connected.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        Ok(vec![
            Entry::posix(path.join("sub"), Kind::Folder, None),
            Entry::posix(path.join("a"), Kind::File, Some(112)),
            Entry::posix(path.join("b"), Kind::File, Some(134)),
        ])
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn location(source: Arc<Source>, path: &str) -> Location {
    Location {
        source,
        path: path.into(),
    }
}

#[gpui_kit::test]
async fn computer_is_read_only_supports_history_and_shows_all_drives(cx: &mut TestAppContext) {
    struct Local;
    impl FileSource for Local {
        fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
            Ok(vec![Entry::posix(
                folder.join("file"),
                Kind::File,
                Some(12),
            )])
        }
        fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| {
                    FilePane::new(
                        Location {
                            source: Arc::new(Local),
                            path: "/".into(),
                        },
                        PaneOptions {
                            parent_at_root: true,
                            ..Default::default()
                        },
                        cx,
                    )
                })
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(550.), px(480.)));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.drives.monitor = None;
        p.drives.items = (0..20)
            .map(|i| Drive::new(format!("/disk{i}"), DriveKind::Local))
            .collect();
        p.drives.items[18].space = Some(Space {
            available: 0,
            total: 0,
        });
        p.drives.items[19].space = Some(Space {
            available: 256,
            total: 1024,
        });
        assert!(p.on_parent());
        p.open(cx);
        assert!(p.is_computer());
        assert!(!p.can_create() && !p.has_selection() && !p.writable());
        p.mark_all(cx);
        assert!(p.marked.is_empty());
        p.step(isize::MAX, cx);
        assert_eq!(p.drives.place, 19);
    });
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find(("place", 19usize)).visible());
        assert!(win.find(("place", 17usize)).visible());
        assert!(win.try_find(("drive-usage", 17usize)).is_none());
        assert!(win.try_find(("drive-usage", 18usize)).is_none());
        let progress = win.find(("drive-usage", 19usize));
        assert!(progress.visible());
        assert_eq!(progress.role(), Some(gpui_kit::Role::ProgressIndicator));
        assert!(
            progress
                .label()
                .unwrap()
                .contains(&itinavis::label("drive_used"))
        );
        let row = win.find(("place", 19usize)).bounds();
        let bar = progress.bounds();
        assert!(row.top() < bar.top() && bar.bottom() < row.bottom());
        assert!(bar.size.width > row.size.width * 0.5);
    })
    .unwrap();
    pane.update(cx, |p, cx| p.open(cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(!p.is_computer());
        assert_eq!(p.folder.path, Path::new("/disk19"));
        p.history(false, cx);
        assert!(p.is_computer());
        p.history(false, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/"));
        p.history(true, cx);
        assert!(p.is_computer());
        p.history(true, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| assert_eq!(p.folder.path, Path::new("/disk19")));
}

#[gpui_kit::test]
async fn local_drive_picker_and_search_keep_custom_system_and_fallback_icons(
    cx: &mut TestAppContext,
) {
    use super::computer::{DriveImage, Volume};
    use gpui_kit::assets::IconName;

    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(itinavis_files::LocalFiles),
        path: temp.path().to_owned(),
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1024.), px(720.)));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        let root = temp.path();
        let drives = vec![
            Drive::new(root, DriveKind::Local),
            Drive::new(root.join("usb"), DriveKind::Removable),
            Drive::new(root.join("shared"), DriveKind::Network),
        ];
        let catalog = &p.drives.monitor.as_ref().unwrap().0;
        catalog.update(cx, |catalog, _| {
            catalog.drives.clone_from(&drives);
            for drive in &drives[..2] {
                #[cfg(windows)]
                let icon = Some(Arc::new(gpui_kit::RenderImage::new(vec![
                    image::Frame::new(image::RgbaImage::new(16, 16)),
                ])));
                #[cfg(not(windows))]
                let icon = None;
                catalog.extras.insert(
                    drive.root.clone(),
                    Volume {
                        id: drive.root.display().to_string(),
                        icon,
                    },
                );
            }
        });
        p.drives.items = drives;
        p.columns.drives.insert(
            root.display().to_string(),
            serde_json::from_str(r#"{"name":"Cloud storage","icon":"drive_cloud"}"#).unwrap(),
        );
        assert!(
            p.drive_title(&p.drives.items[0], cx)
                .contains("Cloud storage")
        );
        assert!(matches!(
            p.drive_image(&p.drives.items[0], cx),
            DriveImage::Icon(IconName::Cloud)
        ));
        #[cfg(windows)]
        assert!(matches!(
            p.drive_image(&p.drives.items[1], cx),
            DriveImage::System(_)
        ));
        assert!(matches!(
            p.drive_image(&p.drives.items[2], cx),
            DriveImage::Icon(IconName::Network)
        ));
        cx.notify();
    });
    for selector in ["drive-selector", "search_drives"] {
        cx.update_window(window, |_, win, cx| {
            if selector == "search_drives" {
                pane.update(cx, |p, cx| p.search_files(win, cx));
            }
            win.render_frame(cx);
            win.click(selector, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            for i in 0..3usize {
                let icon = win.find(("drive-menu-icon", i));
                assert!(icon.visible() && icon.bounds().size.width > px(0.));
            }
            win.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn history_arrows_offer_nearest_first_jumps_in_each_direction(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let folder = location(Arc::default(), "/first");
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(800.), px(480.)));
    cx.run_until_parked();
    for path in ["/second", "/third", "/fourth"] {
        pane.update(cx, |p, cx| {
            p.step(1, cx);
            p.go_to(path.into(), cx);
        });
        cx.run_until_parked();
    }
    let jump = |cx: &mut TestAppContext, arrow: &'static str, order: &[usize], target: usize| {
        let before = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let bounds = win.find(arrow).bounds();
                win.right_click(arrow, cx);
                bounds
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find(arrow).bounds(), before);
            for ix in 0..4usize {
                assert_eq!(
                    win.try_find(("history-visit", ix)).is_some(),
                    order.contains(&ix)
                );
            }
            for pair in order.windows(2) {
                let first = win.find(("history-visit", pair[0])).bounds();
                let next = win.find(("history-visit", pair[1])).bounds();
                assert!(first.bottom() <= next.top());
            }
            win.click(("history-visit", target), cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    jump(cx, "back", &[2, 1, 0], 1);
    pane.update(cx, |p, _| {
        assert_eq!(p.folder.path, Path::new("/second"));
        assert_eq!(p.current().unwrap().path, Path::new("/second/sub"));
        assert_eq!(p.history.len(), 4);
    });
    jump(cx, "forward", &[2, 3], 3);
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/fourth"));
        assert_eq!(p.history.len(), 4);
        p.history(false, cx);
        assert_eq!(p.history_indices(false).collect::<Vec<_>>(), [1, 0]);
        assert_eq!(p.history_indices(true).collect::<Vec<_>>(), [3]);
        p.visit_history(3, cx);
        assert!(p.load.is_none());
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| assert_eq!(p.folder.path, Path::new("/fourth")));
}

#[gpui_kit::test]
async fn both_arrows_open_the_full_pane_history_without_an_extra_button(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = location(Arc::default(), "/first");
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1000.), px(480.)));
    cx.run_until_parked();
    for path in ["/second", "/third"] {
        pane.update(cx, |p, cx| p.go_to(path.into(), cx));
        cx.run_until_parked();
    }

    // Choose a visit from the opposite side of the cursor via the same submenu.
    for (arrow, target, path) in [("back", 2usize, "/third"), ("forward", 0, "/first")] {
        pane.update(cx, |p, cx| p.visit_history(1, cx));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("pane-history").is_none());
            assert!(win.try_find("pane-actions").is_none());
            win.right_click(arrow, cx);
        })
        .unwrap();
        cx.run_until_parked();
        for key in ["up", "right"] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.press(key, cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            for ix in 0..3usize {
                assert!(win.find(("history-all-visit", ix)).visible());
            }
            win.click(("history-all-visit", target), cx);
        })
        .unwrap();
        cx.run_until_parked();
        pane.update(cx, |p, _| {
            assert_eq!(p.folder.path, Path::new(path));
            assert_eq!(p.history.len(), 3);
        });
    }
}

#[gpui_kit::test]
async fn edit_button_stays_left_of_the_path_in_compact_and_full_headers(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let folder = location(Arc::default(), "/long/path/to/folder");
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    for (width, breadcrumbs) in [(800., true), (360., false), (260., true)] {
        pane.update(cx, |p, cx| {
            p.set_options(
                PaneOptions {
                    breadcrumbs,
                    ..p.options
                },
                cx,
            );
        });
        cx.simulate_window_resize(window, size(px(width), px(480.)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let edit = win.find("edit-address").bounds();
            let path = win.find("current-path").bounds();
            assert!(edit.right() <= path.left());
            assert!(path.left() - edit.right() < win.rem_size() * 0.5);
            assert!(path.size.width > px(0.));
        })
        .unwrap();
    }
}

// Substitute a deterministic mount table, without ever touching the host's network.
fn mounts(pane: &mut FilePane) {
    pane.drives.server = None;
    let mut usb = Drive::new("/usb", DriveKind::Removable);
    usb.label = "Работа".to_owned();
    usb.space = Some(Space {
        available: 0,
        total: 1024,
    });
    pane.drives.items = vec![Drive::new("/", DriveKind::Local), usb];
    pane.drives.remember(&pane.folder.path);
}

#[gpui_kit::test]
fn mount_selection_uses_component_boundaries_and_last_success_per_pane(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    source.connected.store(true, Ordering::Relaxed);
    let mut create = |path| {
        cx.new(|cx| FilePane::new(location(source.clone(), path), PaneOptions::default(), cx))
    };
    let left = create("/work");
    let right = create("/other");
    cx.run_until_parked();
    right.update(cx, |p, cx| {
        let mut settings = p.columns().clone();
        settings.remote.set_width("name", 250);
        settings.remote.brief = true;
        p.set_columns(settings, cx);
    });
    for pane in [&left, &right] {
        pane.update(cx, |p, cx| {
            mounts(p);
            assert_eq!(p.drives.root(Path::new("/usb2")), Path::new("/"));
            assert_eq!(p.drives.root(Path::new("/usb/sub")), Path::new("/usb"));
            p.switch_drive(Path::new("/usb"), cx);
        });
    }
    cx.run_until_parked();
    left.update(cx, |p, cx| p.go_to("/usb/sub".into(), cx));
    cx.run_until_parked();
    for pane in [&left, &right] {
        pane.update(cx, |p, cx| p.switch_drive(Path::new("/"), cx));
    }
    cx.run_until_parked();
    for (pane, expected) in [(&left, "/work"), (&right, "/other")] {
        pane.update(cx, |p, cx| {
            assert_eq!(p.folder.path, Path::new(expected));
            p.switch_drive(Path::new("/usb"), cx);
        });
    }
    cx.run_until_parked();
    right.update(cx, |p, _| {
        assert_eq!(p.folder.path, Path::new("/usb"));
        assert!(p.brief());
        assert_eq!(p.columns().remote.fields[0].width, 250);
    });
    left.update(cx, |p, cx| {
        assert!(!p.brief());
        assert_eq!(p.columns(), &crate::ColumnSettings::default());
        assert_eq!(p.folder.path, Path::new("/usb/sub"));
        let before = p.drives.items.clone();
        p.drives.update(&before[..1], Some(&p.folder.path));
        assert_eq!(p.drives.items.len(), 1);
        assert_eq!(
            p.drives.destination(Path::new("/"), false),
            Path::new("/work")
        );
        p.drives.update(&before, Some(&p.folder.path));
        assert_eq!(p.drives.items.len(), 2);
        assert_eq!(
            p.drives.destination(Path::new("/usb"), false),
            Path::new("/usb/sub")
        );
        p.options.always_root = true;
        p.switch_drive(Path::new("/"), cx);
    });
    cx.run_until_parked();
    left.update(cx, |p, _| assert_eq!(p.folder.path, Path::new("/")));
}

#[gpui_kit::test]
async fn unplugged_drive_keeps_cursor_and_can_be_retried(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let folder = location(source.clone(), "/work");
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(380.), px(420.)));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        mounts(p);
        let title = p.drive_title(&p.drives.items[1], cx);
        assert!(title.contains("Работа") && title.contains('0') && title.contains("KiB"));
        p.step(1, cx);
        p.mark(cx);
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(("drive", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.folder.path, Path::new("/work"));
        assert_eq!(p.current().unwrap().path, Path::new("/work/sub"));
        assert_eq!(p.marked.len(), 1);
        assert!(p.error.is_some() && p.ready());
        assert!(!p.drives.last.contains_key(Path::new("/usb")));
    });
    source.connected.store(true, Ordering::Relaxed);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("retry-listing", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.folder.path, Path::new("/usb"));
        assert!(p.error.is_none() && p.retry.is_none() && p.marked.is_empty());
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let selector = win.find("drive-selector").bounds();
        let tile = win.find(("drive", 1usize)).bounds();
        let space = win.find("drive-space").bounds();
        assert!(selector.right() <= tile.left() && tile.right() <= space.left());
        assert!(
            space.right() <= px(380.) && space.size.width > px(110.),
            "{space:?}"
        );
    })
    .unwrap();
    cx.simulate_window_resize(window, size(px(300.), px(420.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("parent").bounds().right() <= win.find("pane-actions").bounds().left());
        win.click("pane-actions", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("down", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| assert_eq!(p.folder.path, Path::new("/work")));
}

#[gpui_kit::test]
async fn remote_selector_uses_only_server_roots_and_works_without_the_bar(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let folder = location(Arc::default(), "/home/user");
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(360.), px(420.)));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.set_server_name("server".into(), cx);
        assert!(p.drives.monitor.is_none());
        assert_eq!(p.drives.items.len(), 2);
        assert_eq!(p.drive_title(&p.drives.items[1], cx), "server · /home/user");
        p.set_options(
            PaneOptions {
                drive_bar: false,
                ..p.options
            },
            cx,
        );
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find_all("drive-bar").is_empty());
        win.click("drive-selector", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| assert!(p.drives.popup.is_some()));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("down", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.drives.popup.is_none());
        assert_eq!(p.folder.path, Path::new("/"));
        p.set_options(
            PaneOptions {
                drive_bar: true,
                drive_selector: false,
                ..p.options
            },
            cx,
        );
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find_all("drive-selector").is_empty());
        assert!(!win.find_all("drive-bar").is_empty());
        pane.update(cx, |p, cx| p.drive_menu(win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| assert!(p.drives.popup.is_none()));
}

#[gpui_kit::test]
fn status_fields_distinguish_cursor_and_marks_and_can_be_hidden(cx: &mut TestAppContext) {
    use itinavis::label;
    let pane = cx.new(|cx| {
        FilePane::new(
            location(Arc::default(), "/work"),
            PaneOptions::default(),
            cx,
        )
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.status_text(), format!("{} · [..]", label("cursor_name")));
        p.set_mask("a".into(), cx);
        p.step(1, cx);
        p.entries[0].metadata.permissions = Some(0o640);
        let bytes = crate::format_size(112, false);
        assert_eq!(
            p.status_text(),
            format!("{} · a · {bytes}", label("cursor_name"))
        );
        p.mark(cx);
        assert_eq!(
            p.status_text(),
            format!("{} 1 {} 1 · {bytes}", label("marked"), label("marked_of"))
        );
        let mut options = PaneOptions::default();
        options.status_fields.counts = false;
        options.status_fields.metadata = true;
        p.set_options(options, cx);
        assert_eq!(
            p.status_text(),
            format!(
                "{} · {bytes} · {} · 0640",
                label("marked"),
                label("cursor_name")
            )
        );
        options.status_fields.size = false;
        options.status_fields.metadata = false;
        options.status_fields.name = false;
        p.set_options(options, cx);
        assert!(p.item_status().is_none());
        p.mark(cx);
        options.status_fields.total = true;
        p.set_options(options, cx);
        assert_eq!(p.status_text(), format!("{} · 1", label("items")));
    });
}

#[gpui_kit::test]
fn marked_size_tracks_partial_results_and_refiltering(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| {
        FilePane::new(
            location(Arc::default(), "/work"),
            PaneOptions::default(),
            cx,
        )
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.mark_all(cx);
        assert_eq!(p.marked.len(), 3);
        assert_eq!((p.marked_size.known, p.marked_size.bytes), (2, 246));
        p.set_mask("a".into(), cx);
        assert_eq!(p.marked.len(), 1);
        assert_eq!((p.marked_size.known, p.marked_size.bytes), (1, 112));
        p.step(1, cx);
        p.mark(cx);
        assert_eq!((p.marked_size.known, p.marked_size.bytes), (0, 0));
    });
}
