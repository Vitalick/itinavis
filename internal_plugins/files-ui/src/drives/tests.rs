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

#[test]
fn closed_selector_uses_the_volume_identifier_instead_of_the_mount_label() {
    use super::header::selector_id;
    for (device, id) in [
        ("/dev/sda1", "/sda1"),
        ("/dev/nvme0n1p2", "/nvme0n1p2"),
        #[cfg(target_os = "macos")]
        ("/dev/disk3s1", "disk3s1"),
        #[cfg(not(target_os = "macos"))]
        ("/dev/disk3s1", "/disk3s1"),
        ("/dev/mapper/data", "/data"),
    ] {
        assert_eq!(
            selector_id(Path::new("/media/Photo archive"), Some(Path::new(device))).as_ref(),
            id
        );
    }
    assert_eq!(selector_id(Path::new("/"), None).as_ref(), "/");
    assert_eq!(selector_id(Path::new("/mnt/sd1"), None).as_ref(), "/sd1");
    #[cfg(windows)]
    for (path, id) in [
        (r"c:\", "C"),
        (r"\\?\D:\", "D"),
        (r"\\server\photos\", "photos"),
    ] {
        assert_eq!(selector_id(Path::new(path), None).as_ref(), id);
    }
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
async fn mac_disk_picker_pairs_identifiers_with_names_and_navigates_by_path(
    cx: &mut TestAppContext,
) {
    use crate::DriveLabels;
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = Location {
                source: Arc::new(Local),
                path: "/".into(),
            };
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.drives.monitor = None;
        let mut root = Drive::new("/", DriveKind::Local);
        root.device = Some("/dev/disk3s3s1".into());
        root.label = "Macintosh HD".into();
        let mut usb = Drive::new("/Volumes/Untitled", DriveKind::Removable);
        usb.device = Some("/dev/disk4s1".into());
        assert_eq!(p.drive_caption(&usb, cx).as_ref(), "disk4s1 Untitled");
        usb.label = "Untitled".into();
        p.drives.items = vec![root, usb];
        for (drive, id, name) in [
            (&p.drives.items[0], "disk3s3s1", "Macintosh HD"),
            (&p.drives.items[1], "disk4s1", "Untitled"),
        ] {
            assert_eq!(p.drive_caption(drive, cx).as_ref(), format!("{id} {name}"));
            assert_eq!(
                p.drive_caption_for(drive, DriveLabels::Letter, cx).as_ref(),
                id
            );
            assert_eq!(
                p.drive_caption_for(drive, DriveLabels::IconName, cx)
                    .as_ref(),
                name
            );
        }
        cx.notify();
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("drive-selector-root").label(), Some("disk3s3s1"));
        win.click("drive-selector", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let usb = win.within("popup-menu").find(3usize);
        assert!(
            usb.label()
                .unwrap()
                .starts_with("disk4s1 Untitled · /Volumes/Untitled")
        );
        win.within("popup-menu").click(3usize, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(pane.read(cx).folder.path, Path::new("/Volumes/Untitled"));
        assert_eq!(win.find("drive-selector-root").label(), Some("disk4s1"));
        let picker = win.find("drive-selector");
        let hint = picker.label().unwrap();
        assert!(hint.contains("disk4s1 Untitled · /Volumes/Untitled"));
        assert!(!hint.contains("/dev/"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn computer_is_read_only_supports_history_and_shows_all_drives(cx: &mut TestAppContext) {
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
    let before = cx
        .update_window(window, |_, win, cx| {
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
                    .contains(&itinavis::label("drives.used"))
            );
            let row = win.find(("place", 19usize)).bounds();
            let bar = progress.bounds();
            assert!(row.top() < bar.top() && bar.bottom() < row.bottom());
            assert!(bar.size.width > row.size.width * 0.5);
            assert!(pane.read(cx).drives.current(Path::new("/")).is_none());
            win.find("drive-selector").bounds()
        })
        .unwrap();
    pane.update(cx, |p, cx| p.open(cx));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("drive-selector").bounds(), before);
        assert_eq!(win.find("drive-selector-root").label(), Some("/disk19"));
        // A device discovered later replaces the provisional mount name
        // without changing the button or the directory it points to.
        pane.update(cx, |p, cx| {
            p.drives.items[19].device = Some("/dev/mapper/archive-encrypted".into());
            cx.notify();
        });
        win.render_frame(cx);
        let selector = win.find("drive-selector");
        assert_eq!(selector.bounds(), before);
        assert!(
            selector
                .label()
                .unwrap()
                .contains("/dev/mapper/archive-encrypted")
        );
        assert_eq!(
            win.find("drive-selector-root").label(),
            Some("/archive-encrypted")
        );
    })
    .unwrap();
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
async fn drive_tiles_keep_catalog_order_and_offer_hidden_drives_in_overflow(
    cx: &mut TestAppContext,
) {
    use gpui_kit::component::ActiveTheme;

    #[cfg(windows)]
    let roots = [r"C:\", r"D:\", r"E:\", r"F:\"];
    #[cfg(not(windows))]
    let roots = ["/C", "/D", "/E", "/F"];
    let labels = [
        "OS",
        "Документы отдела продаж",
        "Архив",
        "Shared cloud files",
    ];
    let folder = Location {
        source: Arc::new(Local),
        path: roots[0].into(),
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
    cx.simulate_window_resize(window, size(px(1560.), px(680.)));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.drives.monitor = None;
        p.drives.items = roots
            .iter()
            .zip(labels)
            .map(|(&path, name)| {
                let mut drive = Drive::new(path, DriveKind::Local);
                drive.space = Some(Space {
                    available: 12_345,
                    total: 45_678,
                });
                drive.label = name.into();
                drive
            })
            .collect();
        cx.notify();
    });
    let mut baseline = None;
    for (selected, next) in [(0, 1usize), (1, 3), (3, 0), (0, 0)] {
        cx.update_window(window, |_, win, cx| {
            win.simulate_mouse_move(gpui_kit::point(px(1.), px(1.)), cx);
            win.render_frame(cx);
            let p = pane.read(cx);
            assert_eq!(p.folder.path, Path::new(roots[selected]));
            let selector = win.find("drive-selector").bounds();
            let short = if cfg!(windows) {
                ["C", "D", "E", "F"][selected]
            } else {
                roots[selected]
            };
            let caption = win.find("drive-selector-root");
            assert_eq!(caption.label(), Some(short));
            let icon = win.find("drive-selector-icon");
            assert!(icon.visible() && icon.bounds().right() <= caption.bounds().left());
            assert_eq!(
                selector.size.width,
                win.rem_size() * if cfg!(windows) { 5. } else { 8. }
            );
            let tiles = std::array::from_fn::<_, 4, _>(|i| win.find(("drive", i)).bounds());
            assert!(
                tiles
                    .windows(2)
                    .all(|pair| pair[0].right() <= pair[1].left())
            );
            let space = win.find("drive-space");
            let info = space.label().unwrap();
            assert!(info.starts_with(&super::label("drives.free")));
            assert!(!info.contains(labels[selected]));
            assert!(
                p.drive_title(&p.drives.items[selected], cx)
                    .contains(labels[selected])
            );
            let geometry = (selector, tiles, space.bounds());
            assert_eq!(baseline.get_or_insert(geometry), &geometry);
            let quads = win.painted_quads();
            for (bounds, active) in std::iter::once((selector, false)).chain(
                tiles
                    .into_iter()
                    .enumerate()
                    .map(|(i, b)| (b, i == selected)),
            ) {
                let center = bounds.scale(win.scale_factor()).center();
                let (fill, edge) = if active {
                    (
                        cx.theme().list_active.opacity(0.92),
                        cx.theme().list_active_border.opacity(0.52),
                    )
                } else {
                    (
                        cx.theme().button.opacity(0.86),
                        cx.theme().border.opacity(0.58),
                    )
                };
                assert!(
                    quads.iter().any(
                        |q| q.bounds.contains(&center) && q.background.as_solid() == Some(fill)
                    )
                );
                assert!(
                    quads
                        .iter()
                        .any(|q| q.bounds.contains(&center) && q.border_color == edge)
                );
            }
            win.hover(("drive", next), cx);
            win.render_frame(cx);
            assert_eq!(selector, win.find("drive-selector").bounds());
            for (i, tile) in tiles.into_iter().enumerate() {
                assert_eq!(tile, win.find(("drive", i)).bounds());
            }
            win.hover("drive-selector", cx);
            win.render_frame(cx);
            assert_eq!(selector, win.find("drive-selector").bounds());
            assert_eq!(tiles[0], win.find(("drive", 0usize)).bounds());
            if selected != next {
                win.click(("drive", next), cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.simulate_window_resize(window, size(px(340.), px(680.)));
    cx.run_until_parked();
    for (trigger, selected, target) in
        [("drive-selector", 0usize, 3usize), ("drive-overflow", 3, 0)]
    {
        pane.update(cx, |p, cx| {
            p.set_options(
                PaneOptions {
                    drive_selector: trigger == "drive-selector",
                    drive_labels: crate::DriveLabels::IconName,
                    ..p.options
                },
                cx,
            );
        });
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(
                win.find(("drive", 3usize)).bounds().left()
                    > win.find("drive-bar").bounds().right()
            );
            let bar = win.find("drive-bar").bounds();
            let x = win.find(("drive", 0usize)).bounds().left();
            for distance in [-13., 13.] {
                win.scroll(
                    "drive-bar",
                    gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(distance))),
                    cx,
                );
                win.render_frame(cx);
                let current = win.find(("drive", 0usize)).bounds().left();
                assert!(
                    (current - x - px(distance.min(0.))).abs() < px(1.),
                    "{current:?} vs {x:?}"
                );
                assert_eq!(bar, win.find("drive-bar").bounds());
            }
            if trigger == "drive-selector" {
                let expected = if cfg!(windows) { "C" } else { "/C" };
                assert_eq!(win.find("drive-selector-root").label(), Some(expected));
            }
            win.click(trigger, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            for (i, label) in labels.iter().enumerate() {
                let item = win.within("popup-menu").find(i + 2);
                assert!(item.label().unwrap().contains(label));
                assert_eq!(item.checked() == Some(true), selected == i);
                assert!(win.find(("drive-menu-icon", i)).visible());
            }
            if target == 3 {
                for _ in 0..5 {
                    win.press("down", cx);
                }
                win.press("enter", cx);
            } else {
                win.within("popup-menu").click(target + 2, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(pane.read(cx).folder.path, Path::new(roots[target]));
            assert!(win.find(("drive", 0usize)).visible());
            for i in 1..4usize {
                assert!(
                    win.find(("drive", i - 1)).bounds().right()
                        <= win.find(("drive", i)).bounds().left()
                );
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn local_drive_picker_and_search_keep_custom_system_and_fallback_icons(
    cx: &mut TestAppContext,
) {
    use super::computer::{DriveImage, Volume};
    use gpui_kit::assets::IconName;

    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("usb")).unwrap();
    std::fs::create_dir(temp.path().join("shared")).unwrap();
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
                        ejectable: false,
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
    let mut geometry = None;
    for ix in [0usize, 1, 2, 0] {
        pane.update(cx, |p, cx| {
            p.switch_drive(&p.drives.items[ix].root.clone(), cx)
        });
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let p = pane.read(cx);
            assert_eq!(p.folder.path, p.drives.items[ix].root);
            let selector = win.find("drive-selector").bounds();
            let neighbor = win.find(("drive", 0usize)).bounds();
            assert_eq!(
                geometry.get_or_insert((selector, neighbor)),
                &(selector, neighbor)
            );
        })
        .unwrap();
    }
    for selector in ["drive-selector", "search.scope.drives"] {
        cx.update_window(window, |_, win, cx| {
            if selector == "search.scope.drives" {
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
            if width == 800. {
                for id in ["back", "forward", "root", "parent", "edit-address"] {
                    let button = win.find(id).bounds();
                    assert!(
                        (button.center().y - path.center().y).abs() <= px(1.),
                        "{id}"
                    );
                }
                let arrow = win.find(("path-separator", 1usize)).bounds();
                let folder = win.find(("path-folder", 1usize)).bounds();
                assert!(arrow.right() <= folder.left());
                assert!((arrow.center().y - folder.center().y - px(1.)).abs() <= px(1.));
            }
        })
        .unwrap();
    }
    cx.simulate_window_resize(window, size(px(1000.), px(480.)));
    cx.run_until_parked();
    for (id, path) in [("parent", "/long/path/to"), ("root", "/")] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
        pane.update(cx, |p, _| assert_eq!(p.folder.path, Path::new(path)));
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("root").disabled(), Some(true));
        assert_eq!(
            win.find(("path-folder", 0usize)).label(),
            Some(itinavis::label("drives.root_name").as_str())
        );
    })
    .unwrap();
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
async fn drive_selector_toggles_at_its_button_and_closes_without_navigating(
    cx: &mut TestAppContext,
) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = location(Arc::default(), "/home");
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1100.), px(680.)));
    cx.run_until_parked();
    for design in crate::FileDesign::ALL {
        pane.update(cx, |p, cx| p.set_design(Some(design), cx));
        let id = if design == crate::FileDesign::Classic {
            "drive-selector"
        } else {
            "browser-drive"
        };
        for expected in [true, false] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.click(id, cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let trigger = win.find(id).bounds();
                if matches!(
                    design,
                    crate::FileDesign::Places | crate::FileDesign::Explorer
                ) {
                    let address = win.find("browser-address").bounds();
                    assert!(trigger.right() < address.left(), "{design:?}");
                }
                let menu = win.try_find("popup-menu");
                assert_eq!(menu.is_some(), expected, "{design:?}");
                if let Some(menu) = menu {
                    let popup = menu.bounds();
                    assert!(
                        (trigger.left() - popup.left()).abs() < px(5.),
                        "{trigger:?} {popup:?}"
                    );
                    assert!(popup.top() >= trigger.bottom() || popup.bottom() <= trigger.top());
                }
                assert_eq!(pane.read(cx).folder.path, Path::new("/home"));
            })
            .unwrap();
        }
    }
}

#[gpui_kit::test]
async fn drive_selector_motion_follows_the_trigger_and_replays_on_open(cx: &mut TestAppContext) {
    use crate::FileDesign;
    use std::time::Duration;

    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let folder = location(Arc::default(), "/home");
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1100.), px(680.)));
    cx.run_until_parked();

    for design in FileDesign::ALL {
        pane.update(cx, |p, cx| p.set_design(Some(design), cx));
        for reduced in [false, false, true] {
            let opening = cx
                .update_window(window, |_, win, cx| {
                    cx.set_reduce_motion(reduced);
                    win.render_frame(cx);
                    pane.update(cx, |p, cx| p.drive_menu(win, cx));
                    win.render_frame(cx);
                    win.find("popup-menu").bounds().origin.y
                })
                .unwrap();
            cx.background_executor
                .advance_clock(Duration::from_millis(200));
            let settled = cx
                .update_window(window, |_, win, cx| {
                    win.render_frame(cx);
                    let y = win.find("popup-menu").bounds().origin.y;
                    win.press("escape", cx);
                    y
                })
                .unwrap();
            cx.run_until_parked();
            pane.update(cx, |p, _| assert!(p.drives.popup.is_none()));
            if reduced {
                assert_eq!(opening, settled, "{design:?}");
            } else if design == FileDesign::Finder {
                assert!(opening > settled, "{design:?} {opening:?} -> {settled:?}");
            } else {
                assert!(opening < settled, "{design:?} {opening:?} -> {settled:?}");
            }
        }
    }
}

#[gpui_kit::test]
async fn local_trash_uses_the_desktop_without_switching_drives(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = Location {
                source: Arc::new(Local),
                path: "/home".into(),
            };
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1024.), px(720.)));
    let requests = cx.new(|cx| {
        cx.subscribe(&pane, |count: &mut usize, _, event, _| {
            if matches!(event, super::PaneEvent::OpenTrash) {
                *count += 1;
            }
        })
        .detach();
        0
    });
    cx.run_until_parked();
    for expected in [1, 2] {
        pane.update(cx, |p, cx| {
            p.drives.items = if expected == 1 {
                vec![Drive::new("/", DriveKind::Local)]
            } else {
                Vec::new()
            };
            cx.notify();
        });
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("drive-selector", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            // The menu collapses adjacent separators when discovery is still pending.
            let trash = if expected == 1 { 4usize } else { 2 };
            let title = itinavis::label(if cfg!(windows) {
                "drives.recycle_bin"
            } else {
                "drives.trash"
            });
            assert_eq!(
                win.within("popup-menu").find(trash).label(),
                Some(title.as_str())
            );
            if expected == 1 {
                win.within("popup-menu").click(trash, cx);
            } else {
                win.press("up", cx);
                win.press("up", cx);
                win.press("enter", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(*requests.read(cx), expected);
            let p = pane.read(cx);
            assert_eq!(p.folder.path, Path::new("/home"));
            assert!(p.drives.popup.is_none());
            assert_eq!(p.search_roots(cx).len(), p.drives.items.len());
        });
    }

    // The computer overview inserts trash between the volumes and folders.
    // Mouse and keyboard must resolve the same row, even with no volumes.
    for (count, expected) in [(0usize, 3), (2, 4)] {
        pane.update(cx, |p, cx| {
            let drives = (0..count)
                .map(|i| Drive::new(format!("/disk{i}"), DriveKind::Local))
                .collect::<Vec<_>>();
            p.drives
                .monitor
                .as_ref()
                .unwrap()
                .0
                .update(cx, |catalog, _| {
                    catalog.drives.clone_from(&drives);
                    catalog.places = vec![("places.home", "/home".into())];
                    catalog.pinned = vec!["/pinned".into()];
                });
            p.drives.items = drives;
            p.show_computer(cx);
            p.step(isize::MIN, cx);
        });
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let row = win.find(("place", count));
            assert!(row.label().unwrap().starts_with(&super::trash_title()));
            assert!(
                win.find(("place", count + 1))
                    .label()
                    .unwrap()
                    .contains("/home")
            );
            assert!(
                win.find(("place", count + 2))
                    .label()
                    .unwrap()
                    .contains("/pinned")
            );
            if count == 0 {
                win.double_click(("place", count), cx);
            } else {
                pane.update(cx, |p, cx| {
                    p.step(count as isize, cx);
                    p.open(cx);
                });
            }
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(*requests.read(cx), expected);
            assert!(pane.read(cx).is_computer());
            assert_eq!(pane.read(cx).folder.path, Path::new("/home"));
        });
    }
}

#[gpui_kit::test]
async fn remote_selector_uses_only_server_roots_and_works_without_the_bar(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let folder = location(Arc::default(), "/home/Разработка");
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
        assert_eq!(
            p.drive_title(&p.drives.items[1], cx),
            "server · /home/Разработка"
        );
    });
    let remote_selector = cx
        .update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let selector = win.find("drive-selector").bounds();
            let bar = win.find("drive-bar").bounds();
            let info = win.find("drive-space").bounds();
            assert!(selector.right() <= bar.left() && bar.right() <= info.left());
            assert!(info.right() <= win.viewport_size().width);
            pane.update(cx, |p, cx| {
                p.set_options(
                    PaneOptions {
                        drive_bar: false,
                        ..p.options
                    },
                    cx,
                );
            });
            selector
        })
        .unwrap();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find_all("drive-bar").is_empty());
        assert_eq!(win.find("drive-selector").bounds(), remote_selector);
        let caption = win.find("drive-selector-root");
        assert_eq!(caption.label(), Some("/"));
        assert!(win.find("drive-selector-icon").visible());
        assert!(
            win.find("drive-selector").bounds().right() <= win.find("drive-space").bounds().left()
        );
        win.click("drive-selector", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| assert!(p.drives.popup.is_some()));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.within("popup-menu").try_find(3usize).is_none());
        win.press("down", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("drive-selector").bounds(), remote_selector);
        assert_eq!(win.find("drive-selector-root").label(), Some("/"));
        assert!(pane.read(cx).drives.popup.is_none());
        assert_eq!(pane.read(cx).folder.path, Path::new("/"));
    })
    .unwrap();
    pane.update(cx, |p, cx| {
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
        assert_eq!(
            p.status_text(),
            format!(
                "{} · [..] · {} · {}",
                label("settings.style.cursor_name"),
                label("usage.folder.space_key"),
                label("usage.folder.space_mark")
            )
        );
        p.set_mask("a".into(), cx);
        p.step(1, cx);
        p.entries[0].metadata.permissions = Some(0o640);
        let bytes = crate::format_size(112, false);
        assert_eq!(
            p.status_text(),
            format!("{} · a · {bytes}", label("settings.style.cursor_name"))
        );
        p.mark(cx);
        assert_eq!(
            p.status_text(),
            format!(
                "{} 1 {} 1 · {bytes}",
                label("selection.marked"),
                label("selection.of")
            )
        );
        let mut options = PaneOptions::default();
        options.status_fields.counts = false;
        options.status_fields.metadata = true;
        p.set_options(options, cx);
        assert_eq!(
            p.status_text(),
            format!(
                "{} · {bytes} · {} · 0640",
                label("selection.marked"),
                label("settings.style.cursor_name")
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
        assert_eq!(p.status_text(), format!("{} · 1", label("status.items")));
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
