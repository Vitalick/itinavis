mod selection;

#[gpui_kit::test]
async fn cursor_glides_over_one_row_without_delaying_selection(cx: &mut TestAppContext) {
    use super::SelectionStyle;
    use std::time::Duration;
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(false);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let sample = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let outline = SelectionStyle::outline(true, cx);
            let quads = win.painted_quads();
            let cursor = quads
                .iter()
                .find(|q| q.border_color == outline && q.bounds.size.width.as_f32() > 150.)
                .expect("one active cursor");
            // GPUI may emit separate quads for an ordinary row's background
            // and outline. The animated layer paints both in a single quad.
            let fill = SelectionStyle::surface(pane.read(cx).options.selection.cursor, true, cx);
            assert!(fill.a > 0.3 && fill.a < 0.85);
            assert!(
                quads
                    .iter()
                    .any(|q| q.bounds == cursor.bounds && q.background.as_solid() == Some(fill)),
                "cursor {:?}, expected {fill:?} at {:?}, reduced={}",
                cursor.background.as_solid(),
                cursor.bounds,
                cx.reduce_motion()
            );
            (
                cursor.bounds.top().as_f32(),
                cursor.bounds.size.height.as_f32(),
            )
        })
        .unwrap()
    };
    let (start, height) = sample(cx);
    pane.update(cx, |p, cx| {
        p.step(1, cx);
        assert!(cursor(p).ends_with("alpha"));
    });
    let (first, _) = sample(cx);
    cx.background_executor
        .advance_clock(Duration::from_millis(32));
    let (middle, _) = sample(cx);
    cx.background_executor
        .advance_clock(Duration::from_millis(65));
    let (end, _) = sample(cx);
    assert_eq!(first, start);
    assert!(start < middle && middle < end, "{start}, {middle}, {end}");
    assert!((end - start - height).abs() <= 1.);
    pane.update(cx, |p, cx| p.step(1, cx));
    let _ = sample(cx);
    cx.background_executor
        .advance_clock(Duration::from_millis(30));
    let (turn, _) = sample(cx);
    assert!(end < turn && turn < end + height);
    pane.update(cx, |p, cx| p.step(-1, cx));
    assert_eq!(sample(cx).0, turn);
    cx.background_executor
        .advance_clock(Duration::from_millis(80));
    assert_eq!(sample(cx).0, end);
    pane.update(cx, |p, cx| p.step(3, cx));
    assert!((sample(cx).0 - end - 3. * height).abs() <= 1.);
    cx.update(|cx| cx.set_reduce_motion(true));
    pane.update(cx, |p, cx| p.step(-4, cx));
    assert_eq!(sample(cx).0, start);
}

use super::{FilePane, ListingStatus, Navigation, PaneOptions};
use gpui_kit::{
    AppContext, ScrollDelta, TestAppContext, point, px, size,
    test::{TestQueryExt, TestWindowExt},
};
use itinavis_files::{Entry, FileSource, Kind, LocalFiles, Location};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Default)]
struct Source(AtomicUsize);

impl FileSource for Source {
    fn is_remote(&self) -> bool {
        true
    }

    fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        self.0.fetch_add(1, Ordering::Relaxed);
        if folder.ends_with("blocked") {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if folder.ends_with("empty") {
            return Ok(vec![]);
        }
        Ok([
            ("alpha", Kind::Folder, None),
            ("beta", Kind::Folder, Some(2)),
            (".a", Kind::File, Some(6)),
            ("a.log", Kind::File, Some(1)),
            ("отчёт1.TXT", Kind::File, Some(4)),
        ]
        .map(|(name, kind, size)| Entry::posix(folder.join(name), kind, size))
        .into())
    }

    fn is_link(&self, _: &Path) -> io::Result<bool> {
        Ok(false)
    }

    fn list_tree(&self, folder: &Path) -> io::Result<Vec<Entry>> {
        if folder.ends_with("alpha") {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if folder.ends_with("beta") {
            return Ok(vec![]);
        }
        self.list(folder)
    }

    fn open(&self, _: &Path) -> io::Result<Box<dyn Read + Send>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn root(source: Arc<Source>) -> Location {
    Location {
        source,
        path: "/root".into(),
    }
}

fn cursor(pane: &FilePane) -> &Path {
    &pane.current().unwrap().path
}

#[gpui_kit::test]
fn native_drag_offers_only_local_files_and_folders(cx: &mut TestAppContext) {
    use std::fs;

    let temp = tempfile::tempdir().unwrap();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().to_owned(),
    };
    let folder = local.path.join("folder");
    let file = local.path.join("100% #1.txt");
    let zip_path = local.path.join("other.zip");
    fs::create_dir(&folder).unwrap();
    fs::write(&file, b"copy").unwrap();
    let mut zip = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
    zip.start_file("member.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    drop(zip.finish().unwrap());

    let mut drag = |location: Location, path: &Path, marked: &[&Path]| {
        let pane = cx.new(|cx| FilePane::new(location, PaneOptions::default(), cx));
        cx.run_until_parked();
        let index = pane.update(cx, |p, _| {
            for mark in marked {
                let i = p.entries.iter().position(|e| e.path == *mark).unwrap();
                p.toggle_mark(i);
            }
            p.entries.iter().position(|e| e.path == path).unwrap()
        });
        cx.update(|cx| {
            let drag = super::FileDrag::default();
            drag.start(&pane.downgrade(), index, path, cx);
            let paths = drag.files().unwrap().native_paths(cx);
            assert_eq!(
                drag.external_payload(cx),
                paths.clone().map(gpui_kit::ExternalDragPayload::Files)
            );
            paths
        })
    };
    let marks = [folder.as_path(), file.as_path()];
    assert_eq!(
        drag(local.clone(), &file, &marks).unwrap().entries(),
        [(folder.clone(), true), (file.clone(), false)]
    );
    assert_eq!(
        drag(local.clone(), &zip_path, &marks).unwrap().entries(),
        [(zip_path.clone(), false)]
    );
    assert_eq!(
        drag(local, &folder, &[]).unwrap().entries(),
        [(folder, true)]
    );
    let archive = super::archive::open(&zip_path, None).unwrap();
    assert!(drag(archive, Path::new("/member.txt"), &[]).is_none());
    // Even an absolute remote path that exists locally must stay in the app.
    let remote = Location {
        source: Arc::new(Source::default()),
        path: temp.path().to_owned(),
    };
    let shadow = remote.path.join("a.log");
    fs::write(&shadow, b"local").unwrap();
    assert!(drag(remote, &shadow, &[]).is_none());
}

#[gpui_kit::test]
fn archive_visits_restore_nested_sources_cursors_and_history(cx: &mut TestAppContext) {
    use super::archive;
    use std::{fs::File, io::Write};
    let dir = tempfile::tempdir().unwrap();
    let host = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let path = dir.path().join("outer.zip");
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    zip.start_file("sub/inner.zip", zip::write::SimpleFileOptions::default())
        .unwrap();
    let mut inner_zip = [0; 22];
    inner_zip[..4].copy_from_slice(b"PK\x05\x06");
    zip.write_all(&inner_zip).unwrap();
    drop(zip.finish().unwrap());
    let outer = archive::open_from(host.at(path.clone()), &path, None).unwrap();
    let sub = outer.at("/sub".into());
    let member = sub.at("/sub/inner.zip".into());
    let temp = tempfile::tempdir().unwrap();
    let copy = temp.path().join("inner.zip");
    std::fs::write(&copy, inner_zip).unwrap();
    let inner = archive::open_from(member.clone(), &copy, Some(temp)).unwrap();
    let pane = cx.new(|cx| {
        FilePane::new(
            host.clone(),
            PaneOptions {
                parent_at_root: false,
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.set_navigation(Navigation::Columns, cx);
        p.step(1, cx);
        assert_eq!(cursor(p), path);
        p.enter_archive(&host, outer.at("/missing".into()), cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.listing_status(), ListingStatus::Failed);
        assert!(p.folder().same_location(&host));
        assert_eq!(cursor(p), path);
        p.enter_archive(&host, outer.clone(), cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.folder().same_location(&outer));
        assert!(p.on_parent() && p.has_parent_row());
        assert_eq!(p.navigation(), Navigation::Columns);
        p.step(1, cx);
        p.open(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.folder().same_location(&sub));
        p.step(1, cx);
        assert_eq!(cursor(p), member.path);
        p.enter_archive(&sub, inner.clone(), cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.folder().same_location(&inner));
        assert!(p.folder().host_folder().same_location(&host));
        assert_eq!(
            p.folder().navigation_label(),
            path.join("sub").join("inner.zip").display().to_string()
        );
        assert!(p.on_parent());
        let parent = super::address::address_visit(p.folder(), "..").unwrap();
        assert!(parent.folder.same_location(&sub));
        assert_eq!(parent.cursor.as_deref(), Some(member.path.as_path()));
        let same =
            super::address::address_visit(p.folder(), &p.folder().navigation_label()).unwrap();
        assert!(same.folder.same_location(&inner));
        let outside = super::address::address_visit(p.folder(), "../../..").unwrap();
        assert!(outside.folder.same_location(&host));
        p.open(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.folder().same_location(&sub));
        assert_eq!(cursor(p), member.path);
        p.history(false, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.folder().same_location(&inner));
        p.history(true, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.folder().same_location(&sub));
        assert_eq!(cursor(p), member.path);
        p.parent(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.folder().same_location(&outer));
        assert_eq!(cursor(p), sub.path);
        p.parent(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.folder().same_location(&host));
        assert_eq!(cursor(p), path);
        // An older background job must not replace the now visible directory.
        p.enter_archive(&sub, inner, cx);
        assert!(p.ready());
    });
}

#[gpui_kit::test]
fn listing_status_tracks_results_reloads_and_cancelled_navigation(cx: &mut TestAppContext) {
    use ListingStatus::{Failed, Pending, Ready};
    let pane = cx.new(|cx| {
        let folder = root(Arc::default()).at("/blocked".into());
        let pane = FilePane::new(folder, PaneOptions::default(), cx);
        assert_eq!(pane.listing_status(), Pending);
        pane
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.listing_status(), Failed);
        p.go_to("/empty".into(), cx);
        assert_eq!(p.listing_status(), Pending);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.listing_status(), Ready);
        p.reload(cx);
        assert_eq!(p.listing_status(), Pending);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.listing_status(), Ready);
        p.go_to("/blocked".into(), cx);
        assert_eq!(p.listing_status(), Pending);
        p.set_path_locked(true, cx);
        assert_eq!(p.listing_status(), Ready);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.listing_status(), Ready);
        p.set_path_locked(false, cx);
        p.go_to("/blocked".into(), cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.ready());
        assert_eq!(p.listing_status(), Failed);
        p.go_to("/another".into(), cx);
        p.set_path_locked(true, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| assert_eq!(p.listing_status(), Failed));
}

#[gpui_kit::test]
async fn remote_listing_has_a_cancellable_loader_and_preserves_the_old_folder(
    cx: &mut TestAppContext,
) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        let token = pane.update(cx, |p, cx| {
            p.step(1, cx);
            p.go_to("/blocked".into(), cx);
            assert!(p.loading_message().unwrap().contains("/blocked"));
            assert_eq!(p.displayed_path(), Path::new("/blocked"));
            assert!(p.current().is_none() && !p.has_selection());
            assert_eq!(p.history_target(false), Some(p.history_ix));
            Arc::downgrade(&p.load.as_ref().unwrap().lifetime)
        });
        win.render_frame(cx);
        assert!(win.find("remote-listing-progress").visible());
        assert!(win.try_find("parent-row").is_none());
        let progress = win.find("remote-listing-progress").bounds();
        let center = win.viewport_size() / 2.;
        assert!((progress.center().x - center.width).abs() < px(2.));
        assert!((progress.center().y - center.height).abs() < px(65.));
        assert!(win.find("cancel-remote-listing").visible());
        win.click("cancel-remote-listing", cx);
        assert!(token.upgrade().is_none());
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.loading_message().is_none());
        assert!(p.error.is_none());
        assert_eq!(cursor(p), Path::new("/root/alpha"));
        p.go_to("/root/alpha".into(), cx);
        p.parent(cx);
        assert!(p.ready());
        assert_eq!(cursor(p), Path::new("/root/alpha"));
        p.go_to("/other/child".into(), cx);
        p.parent(cx);
        assert_eq!(p.displayed_path(), Path::new("/other"));
        p.history(false, cx);
        assert_eq!(p.displayed_path(), Path::new("/root"));
        assert!(p.ready());
        p.go_to("/blocked".into(), cx);
        p.step(1, cx);
        assert!(p.ready());
        assert_eq!(cursor(p), Path::new("/root/beta"));
        p.go_to("/late".into(), cx);
        p.mark(cx);
        assert!(p.ready());
        assert!(p.marked.contains(cursor(p)));
        p.go_to("/late".into(), cx);
        p.set_filter("*.log", cx);
        assert!(p.ready());
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.folder.path, Path::new("/root"));
        assert_eq!(p.listing_status(), ListingStatus::Ready);
        assert!(p.error.is_none());
        assert_eq!(p.filter(), "*.log");
    });
}

#[gpui_kit::test]
fn initial_remote_listing_can_be_cancelled_and_retried(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx));
    pane.update(cx, |p, cx| {
        assert!(p.can_interrupt_navigation());
        p.interrupt_navigation(cx);
        assert!(!p.ready());
        assert!(p.retry.is_some());
        assert_eq!(p.listing_status(), ListingStatus::Failed);
        p.reload(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.ready());
        p.go_to("/blocked".into(), cx);
        assert_eq!(p.displayed_path(), Path::new("/blocked"));
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert!(p.ready() && p.error.is_some());
        assert_eq!(p.displayed_path(), Path::new("/root"));
        assert_eq!(
            p.retry.as_ref().unwrap().0.folder.path,
            Path::new("/blocked")
        );
    });
}

#[gpui_kit::test]
async fn inline_address_keeps_invalid_input_and_cancels_without_navigation(
    cx: &mut TestAppContext,
) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    let edit = |cx: &mut TestAppContext, value: &str, key: &str| {
        cx.update_window(window, |_, win, cx| {
            pane.update(cx, |p, cx| p.edit_path(win, cx));
            win.render_frame(cx);
            assert!(win.find("address-input").visible());
            win.input(value, cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    edit(cx, "/root/blocked", "enter");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("address-input").value(), Some("/root/blocked"));
        assert!(pane.read(cx).error.is_some());
        assert_eq!(pane.read(cx).folder().path, Path::new("/root"));
    })
    .unwrap();
    edit(cx, "/root/beta", "escape");
    pane.update(cx, |p, _| {
        assert!(p.address.is_none());
        assert!(p.error.is_none() && p.retry.is_none());
        assert_eq!(p.listing_status(), ListingStatus::Failed);
        assert_eq!(p.folder.path, Path::new("/root"));
    });
    edit(cx, "/root/папка с пробелами", "enter");
    pane.update(cx, |p, _| {
        assert_eq!(p.listing_status(), ListingStatus::Ready);
        assert!(p.address.is_none());
        assert!(p.on_parent());
        assert_eq!(p.folder.path, Path::new("/root/папка с пробелами"));
        assert_eq!(super::directory(&p.folder, "../../.."), None);
        assert_eq!(
            super::directory(&p.folder, "../alpha"),
            Some(PathBuf::from("/root/alpha"))
        );
        assert_eq!(super::directory(&p.folder, "ssh://name:password@foo"), None);
    });
}

#[gpui_kit::test]
fn remote_space_policy_and_queue_cancel_only_the_requested_folder(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(1, cx);
        p.measure(cx);
        assert!(p.marked.contains(cursor(p)) && p.scan.is_none());
        p.measure(cx);
        p.set_options(
            PaneOptions {
                auto_measure_remote: true,
                ..Default::default()
            },
            cx,
        );
        p.measure(cx);
        let running = p.scan.as_ref().unwrap().scan.clone();
        p.measure(cx);
        assert!(p.marked.is_empty() && !running.is_cancelled());
        p.step(1, cx);
        p.measure(cx);
        assert!(p.measurement_pending(Path::new("/root/beta")));
        p.stop_measurement(Path::new("/root/beta"), cx);
        assert!(!p.measurement_pending(Path::new("/root/beta")));
        assert!(!running.is_cancelled());
        p.stop_measurement(Path::new("/root/alpha"), cx);
        assert!(running.is_cancelled());
        assert_eq!(p.selected_items()[0].path, Path::new("/root/beta"));
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| assert!(p.scan.is_none()));
}

#[gpui_kit::test]
fn remote_names_and_commands_respect_source_and_current_selection(cx: &mut TestAppContext) {
    use super::PaneCommand::{Copy, Create, Delete, Edit, Move, View};
    let options = PaneOptions {
        brackets: true,
        trailing_separator: true,
        show_dots: false,
        ..Default::default()
    };
    let pane = cx.new(|cx| FilePane::new(root(Arc::default()), options, cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.entry_name(Path::new("/root/alpha"), true), "[alpha]/");
        let hidden = Path::new("/root/.a");
        assert!(!p.entries.iter().any(|e| e.path == hidden));
        for action in [Create, Copy, Move, Delete, View, Edit] {
            assert!(!p.command_enabled(Some(action), hidden));
        }
        p.set_options(
            PaneOptions {
                show_hidden: true,
                ..options
            },
            cx,
        );
        p.set_filter(".?", cx);
        assert_eq!(p.filter(), ".?");
        p.step(1, cx);
        assert_eq!(cursor(p), hidden);
        assert!(p.command_enabled(None, hidden));
        for action in [Create, Copy, Move, Delete, View, Edit] {
            assert!(p.command_enabled(Some(action), hidden));
        }
        p.clear_filter(cx);
        p.mark_mask("*.log", true, cx);
        assert!(!p.command_enabled(None, hidden));
        p.set_options(options, cx);
        assert!(!p.entries.iter().any(|e| e.path == hidden));
    });
}

#[cfg(windows)]
#[test]
fn dot_name_and_native_hidden_attribute_are_independent_on_windows() {
    let mut entry = Entry::posix(".config".into(), Kind::File, Some(0));
    entry.hidden = false;
    let mut options = PaneOptions::default();
    assert!(super::filter::visible(&entry, options));
    options.show_dots = false;
    assert!(!super::filter::visible(&entry, options));
    options.show_dots = true;
    entry.hidden = true;
    assert!(!super::filter::visible(&entry, options));
    options.show_hidden = true;
    assert!(super::filter::visible(&entry, options));
}

#[gpui_kit::test]
async fn vertical_split_keeps_a_file_row_accessible_without_changing_options(
    cx: &mut TestAppContext,
) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    for height in [128., 96., 52., 420.] {
        cx.simulate_window_resize(window, size(px(620.), px(height)));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let row = win.find("parent-row");
            assert!(
                row.visible() && row.bounds().bottom() <= px(height),
                "{height} {:?}",
                row.bounds()
            );
            if height >= 96. {
                assert!(win.find("drive-selector").visible());
                assert!(win.find("parent").visible());
            }
            if height == 128. {
                let first = win.find(Arc::<Path>::from(Path::new("/root/alpha")));
                assert!(first.visible() && first.bounds().bottom() <= px(height));
            }
            if height == 420. {
                assert!(win.find("columns-menu").visible());
                assert!(win.find("item-status").visible());
            }
        })
        .unwrap();
    }
    pane.update(cx, |p, _| assert_eq!(p.options, PaneOptions::default()));
}

#[gpui_kit::test]
async fn context_command_checks_the_path_again_before_dispatch(cx: &mut TestAppContext) {
    use super::{PaneCommand, PaneEvent};
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(620.), px(480.)));
    let events = cx.new(|cx| {
        cx.subscribe(&pane, |events: &mut Vec<_>, pane, event, cx| {
            if let PaneEvent::Command(command) = event {
                events.push((*command, cursor(pane.read(cx)).to_owned()));
            }
        })
        .detach();
        Vec::new()
    });
    cx.run_until_parked();
    let path = Path::new("/root/a.log");
    for changed in [true, false] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.right_click(Arc::<Path>::from(path), cx);
        })
        .unwrap();
        cx.run_until_parked();
        pane.update(cx, |p, cx| {
            assert_eq!(cursor(p), path);
            if changed {
                p.step(1, cx);
            }
        });
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            // Open, Rename, View
            win.press("down", cx);
            win.press("down", cx);
            win.press("down", cx);
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        events.update(cx, |items, _| {
            if changed {
                assert!(items.is_empty());
            } else {
                assert_eq!(items, &[(PaneCommand::View, path.to_owned())]);
            }
        });
    }
}

#[gpui_kit::test]
fn opening_a_folder_selects_parent_and_returning_selects_the_folder_left_behind(
    cx: &mut TestAppContext,
) {
    let pane = cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.on_parent() && p.current().is_none() && !p.can_create());
        p.set_mask("b*".into(), cx);
        assert!(p.on_parent());
        p.step(1, cx);
        assert_eq!(cursor(p), Path::new("/root/beta"));
        p.open(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root/beta"));
        assert_eq!(p.entries.len(), 1);
        assert!(p.on_parent() && p.selected_items().is_empty());
        p.clear_filter(cx);
        assert!(p.on_parent());
        p.open(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root"));
        assert_eq!(cursor(p), Path::new("/root/beta"));
        p.go_to("/".into(), cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(!p.has_parent_row() && !p.on_parent());
        assert_eq!(cursor(p), Path::new("/alpha"));
        p.set_options(
            PaneOptions {
                parent_at_root: true,
                ..Default::default()
            },
            cx,
        );
        p.step(isize::MIN, cx);
        assert!(p.has_parent_row() && !p.on_parent());
        assert_eq!(cursor(p), Path::new("/alpha"));
    });
}

#[gpui_kit::test]
async fn parent_row_targets_the_current_folder_and_still_navigates_when_filtered(
    cx: &mut TestAppContext,
) {
    let source = Arc::new(Source::default());
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let folder = root(source.clone());
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(1, cx);
        p.mark(cx);
        p.step(isize::MAX, cx);
        p.navigate_side(false, cx);
        assert!(p.on_parent());
        p.sort(false, cx);
        assert!(p.on_parent() && p.current().is_none());
        assert_eq!(p.selected_items().len(), 1);
        assert_eq!(p.selected_items()[0].path, Path::new("/root/alpha"));
        p.measure(cx);
        assert_eq!(p.selected_items().len(), 1);
        assert_eq!(p.selected_items()[0].path, Path::new("/root"));
        assert_eq!(p.selected_items()[0].kind, Kind::Folder);
        // Automatic measurements of remote folders are off.
        assert!(p.scan.is_none() && p.selected_file().is_none());
        p.measure(cx);
        assert!(!p.has_selection() && !p.can_move() && !p.can_create());
        assert!(p.selected_items().is_empty());
        p.mark_all(cx);
        assert_eq!(p.marked.len(), 4);
        p.set_mask("missing*".into(), cx);
        assert!(p.entries.is_empty() && p.marked.is_empty() && p.on_parent());
        p.measure(cx);
        assert_eq!(p.selected_items()[0].path, Path::new("/root"));
    });
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.double_click("parent-row", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/"));
        assert!(!p.has_parent_row());
        p.set_options(
            PaneOptions {
                parent_at_root: true,
                ..Default::default()
            },
            cx,
        );
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.double_click("parent-row", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(source.0.load(Ordering::Relaxed), 2);
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/"));
        assert!(!p.on_parent());
        p.clear_filter(cx);
        p.go_to("/root/alpha/beta".into(), cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(isize::MIN, cx);
        p.open(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root/alpha"));
        assert_eq!(cursor(p), Path::new("/root/alpha/beta"));
        p.set_options(
            PaneOptions {
                left_to_root: true,
                ..Default::default()
            },
            cx,
        );
        p.navigate_side(false, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/"));
        p.go_to("/empty".into(), cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert!(p.entries.is_empty() && p.hidden.is_empty());
        assert!(p.on_parent() && p.can_create() && !p.has_selection());
    });
}

#[gpui_kit::test]
async fn hidden_attributes_brackets_and_styles_do_not_change_real_names_or_geometry(
    cx: &mut TestAppContext,
) {
    let source = Arc::new(Source::default());
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let folder = root(source.clone());
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let name = Path::new("/root/[alpha]");
    pane.update(cx, |p, cx| {
        p.entries[0].path = name.into();
        p.entries[0].hidden = true;
        p.entries[1].system = true;
        p.set_options(
            PaneOptions {
                brackets: true,
                show_hidden: true,
                ..Default::default()
            },
            cx,
        );
        assert!(p.entries.iter().all(|e| !e.system));
        p.set_mask("[alpha]".into(), cx);
        p.step(1, cx);
        assert_eq!(cursor(p), name);
        assert_eq!(p.selected_items()[0].path, name);
    });
    let bounds = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let row = win.find(Arc::<Path>::from(name));
            assert_eq!(row.label(), Some("[[alpha]]"));
            assert!(win.find("attribute-overlay").visible());
            assert_eq!(row.bounds().top(), win.find("parent-row").bounds().bottom());
            row.bounds()
        })
        .unwrap()
    };
    let initial = bounds(cx);
    pane.update(cx, |p, cx| {
        p.mark(cx);
        p.set_active(false, cx);
    });
    assert_eq!(bounds(cx), initial);
    pane.update(cx, |p, cx| p.step(-1, cx));
    assert_eq!(bounds(cx), initial);
    pane.update(cx, |p, cx| {
        p.set_options(
            PaneOptions {
                show_system: true,
                ..Default::default()
            },
            cx,
        );
        assert!(p.entries.is_empty() && p.marked.is_empty());
        p.clear_filter(cx);
        assert!(p.entries.iter().all(|e| !e.hidden));
        assert!(p.entries.iter().any(|e| e.system));
    });
    for (mode, badge, count) in [
        (Navigation::Panels, true, 1),
        (Navigation::Tree, true, 2),
        (Navigation::Tree, false, 0),
    ] {
        pane.update(cx, |p, cx| {
            p.set_navigation(mode, cx);
            p.set_options(
                PaneOptions {
                    hidden_overlay: badge,
                    ..p.options
                },
                cx,
            );
        });
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find_all("attribute-overlay").len(), count);
        })
        .unwrap();
    }
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
}

#[gpui_kit::test]
fn changing_pane_visibility_does_not_retarget_a_hidden_selection(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| {
        FilePane::new(
            root(Arc::default()),
            PaneOptions {
                show_hidden: true,
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        let hidden = p.entries.iter().position(|e| e.hidden).unwrap();
        p.select(hidden, cx);
        p.mark(cx);
        assert!(p.has_selection());
        p.set_options(PaneOptions::default(), cx);
        assert!(!p.entries.is_empty());
        assert!(p.on_parent());
        assert!(!p.has_selection());
        assert!(p.selected_items().is_empty());
    });
}

#[gpui_kit::test]
fn history_remembers_the_selected_folder_before_moving_a_column(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.set_navigation(Navigation::Columns, cx);
        p.select(1, cx);
        assert_eq!(cursor(p), Path::new("/root/beta"));
        p.open(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root/beta"));
        p.history(false, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| assert_eq!(cursor(p), Path::new("/root/beta")));
}

#[gpui_kit::test]
fn local_tree_and_columns_return_to_each_selected_folder(cx: &mut TestAppContext) {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: package.parent().unwrap().to_owned(),
    };
    let pane = cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx));
    cx.run_until_parked();
    let levels = [
        package.to_owned(),
        package.join("src"),
        package.join("src/navigation"),
    ];
    for mode in [Navigation::Tree, Navigation::Columns] {
        pane.update(cx, |p, cx| p.set_navigation(mode, cx));
        for path in &levels {
            pane.update(cx, |p, cx| {
                let i = p.entries.iter().position(|e| e.path == *path).unwrap();
                p.select(i, cx);
                p.navigate_side(true, cx);
            });
            cx.run_until_parked();
            pane.update(cx, |p, _| {
                assert_eq!(&p.folder.path, path);
                assert!(p.on_parent());
            });
        }
        for path in levels.iter().rev() {
            pane.update(cx, |p, cx| p.navigate_side(false, cx));
            cx.run_until_parked();
            pane.update(cx, |p, _| {
                assert_eq!(p.folder.path, path.parent().unwrap());
                assert_eq!(cursor(p), path);
            });
        }
    }
}

#[gpui_kit::test]
async fn columns_fit_the_nearest_levels_after_navigation_and_resize(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1060.), px(420.)));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.set_navigation(Navigation::Columns, cx);
        p.step(1, cx);
    });
    cx.run_until_parked();
    let mut folder = PathBuf::from("/root");
    for _ in 0..3 {
        pane.update(cx, |p, cx| p.navigate_side(true, cx));
        cx.run_until_parked();
        pane.update(cx, |p, cx| {
            assert!(p.on_parent());
            p.step(1, cx);
        });
        cx.run_until_parked();
        folder.push("alpha");
        for width in [1060., 900., 760., 510., 360., 900.] {
            cx.simulate_window_resize(window, size(px(width), px(420.)));
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let viewport = win.find("levels").bounds();
                let active = win.find(Arc::<Path>::from(folder.join("alpha"))).bounds();
                let preview = win
                    .find(Arc::<Path>::from(folder.join("alpha/alpha")))
                    .bounds();
                if width >= 760. {
                    let parent = win.find(Arc::<Path>::from(folder.as_path())).bounds();
                    assert!(parent.left() >= viewport.left(), "{width}: {parent:?}");
                    assert!(parent.right() <= active.left());
                }
                assert!(active.left() >= viewport.left(), "{width}: {active:?}");
                assert!(active.right() <= preview.left());
                assert!(preview.right() <= viewport.right(), "{width}: {preview:?}");
            })
            .unwrap();
        }
    }
}

#[gpui_kit::test]
async fn tree_expansion_and_column_navigation_preserve_the_active_listing(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let folder = root(source.clone());
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(510.), px(420.)));
    cx.run_until_parked();
    let path = |name: &str| Arc::<Path>::from(Path::new(name));
    pane.update(cx, |p, cx| {
        assert_eq!(p.navigation(), Navigation::Panels);
        p.step(1, cx);
        p.mark(cx);
        p.set_navigation(Navigation::Tree, cx);
        assert_eq!(cursor(p), Path::new("/root/alpha"));
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut tree = win.within("folders");
        tree.within(path("/root/alpha")).click("expand", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(source.0.load(Ordering::Relaxed), 2);
    pane.update(cx, |p, _| {
        assert_eq!(p.folder.path, Path::new("/root"));
        assert!(p.marked.contains(cursor(p)));
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut tree = win.within("folders");
        assert!(tree.find(path("/root/alpha/beta")).visible());
        tree.click(path("/root/alpha"), cx);
        win.render_frame(cx);
        let token = Arc::downgrade(&pane.read(cx).load.as_ref().unwrap().lifetime);
        let mut tree = win.within("folders");
        assert_eq!(tree.find(path("/root/alpha")).selected(), Some(true));
        assert_eq!(tree.find(path("/root")).selected(), Some(false));
        tree.click(path("/root/alpha"), cx);
        assert!(
            token.upgrade().is_some(),
            "duplicate click restarted the listing"
        );
        win.render_frame(cx);
        win.within("folders").click(path("/root"), cx);
        assert!(token.upgrade().is_none());
        assert!(pane.read(cx).ready());
        win.render_frame(cx);
        win.within("folders").click(path("/root/alpha"), cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root/alpha"));
        assert!(p.on_parent());
        p.step(1, cx);
        p.mark(cx);
        p.set_navigation(Navigation::Columns, cx);
        assert!(p.marked.contains(cursor(p)));
    });
    cx.run_until_parked();
    let calls = source.0.load(Ordering::Relaxed);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let active = win.find(path("/root/alpha/alpha")).bounds();
        let child = win.find(path("/root/alpha/alpha/beta")).bounds();
        assert!(active.right() <= child.left());
        assert_eq!(
            active.top(),
            win.find(path("/root/alpha/alpha/alpha")).bounds().top()
        );
        win.click(path("/root/alpha/alpha/beta"), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(source.0.load(Ordering::Relaxed), calls + 1);
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root/alpha/alpha"));
        assert_eq!(cursor(p), Path::new("/root/alpha/alpha/beta"));
        p.navigate_side(true, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.on_parent());
        p.step(1, cx);
    });
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            win.find(path("/root/alpha/alpha/beta/alpha/alpha"))
                .visible()
        );
        win.scroll("levels", ScrollDelta::Pixels(point(px(800.), px(0.))), cx);
        assert!(win.find(path("/root/alpha/beta")).visible());
    })
    .unwrap();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root/alpha/alpha/beta"));
        p.navigate_side(false, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(cursor(p), Path::new("/root/alpha/alpha/beta"));
        p.navigate_side(true, cx);
    });
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.scroll("levels", ScrollDelta::Pixels(point(px(800.), px(0.))), cx);
        win.click(path("/root/alpha/beta"), cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder.path, Path::new("/root/alpha"));
        assert_eq!(cursor(p), Path::new("/root/alpha/beta"));
        p.step(-1, cx);
        p.step(1, cx);
        p.mark(cx);
        p.set_navigation(Navigation::Panels, cx);
        assert_eq!(cursor(p), Path::new("/root/alpha/beta"));
        assert!(p.marked.contains(cursor(p)));
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.navigation(), Navigation::Panels);
        assert_eq!(cursor(p), Path::new("/root/alpha/beta"));
    });
}

#[gpui_kit::test]
async fn partial_scan_details_show_the_remote_path_and_survive_filtering(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let action = |cx: &mut TestAppContext, action: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if action == "escape" {
                win.press(action, cx);
            } else {
                win.click(action, cx);
            }
        })
        .unwrap();
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
    };
    let check_details = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let report = win.find_by_label(&itinavis::label("usage.scan.details"));
            let text = report.value().unwrap();
            assert!(text.contains("/root/alpha"), "{text}");
            assert!(text.contains(&io::Error::from(io::ErrorKind::PermissionDenied).to_string()));
        })
        .unwrap();
    };
    action(cx, "size-map");
    action(cx, "activity.current");
    action(cx, "space-errors");
    check_details(cx);
    action(cx, "escape");
    action(cx, "job-hide");
    pane.update(cx, |p, cx| {
        assert!(p.map.is_none() && p.partial.is_some());
        p.toggle_map(cx);
        assert!(p.scan.is_none());
        p.set_mask("*.log".into(), cx);
        assert!(p.map.is_some());
        assert!(p.partial.is_some());
    });
    action(cx, "scan-details");
    check_details(cx);
    action(cx, "escape");
    pane.update(cx, |p, cx| {
        assert!(p.map_open());
        p.go_to("/new".into(), cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert!(!p.map_open());
        assert!(p.partial.is_none());
    });
}

#[gpui_kit::test]
fn failed_and_superseded_visits_keep_the_last_successful_location(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.go_to("/obsolete".into(), cx);
        p.go_to("/next".into(), cx);
        p.reload(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder().path, Path::new("/next"));
        p.history(false, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder().path, Path::new("/root"));
        assert!(p.on_parent());
        p.step(2, cx);
        p.mark(cx);
        p.go_to("/blocked".into(), cx);
        assert!(!p.ready());
        assert_eq!(p.folder().path, Path::new("/root"));
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.ready());
        assert!(p.error.as_deref().unwrap().contains("blocked"));
        assert_eq!(cursor(p), Path::new("/root/beta"));
        assert!(p.marked.contains(cursor(p)));
        p.history(true, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.folder().path, Path::new("/next"));
        assert!(p.error.is_none());
        assert!(p.marked.is_empty());
        p.history(false, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| assert_eq!(cursor(p), Path::new("/root/beta")));
}

#[gpui_kit::test]
fn sorting_keeps_folders_first_and_the_cursor_on_its_path(cx: &mut TestAppContext) {
    let source = Arc::new(Source::default());
    let pane = cx.new(|cx| FilePane::new(root(source.clone()), PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(2, cx);
        let target = PathBuf::from(cursor(p));
        p.mark(cx);
        for (size, folder, file) in [
            (false, "beta", "отчёт1.TXT"),
            (false, "alpha", "a.log"),
            (true, "beta", "отчёт1.TXT"),
            (true, "beta", "a.log"),
        ] {
            p.sort(size, cx);
            assert!(p.entries[0].path.ends_with(folder));
            assert_eq!(p.entries[1].kind, Kind::Folder);
            assert!(p.entries[2].path.ends_with(file));
            assert_eq!(cursor(p), target);
            assert!(p.marked.contains(cursor(p)));
        }
    });
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
}

#[gpui_kit::test]
fn filtering_cancels_pending_remote_navigation_and_survives_the_next_visit(
    cx: &mut TestAppContext,
) {
    let source = Arc::new(Source::default());
    let make = |cx: &mut TestAppContext| {
        cx.new(|cx| FilePane::new(root(source.clone()), PaneOptions::default(), cx))
    };
    let pane = make(cx);
    let other = make(cx);
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.select(2, cx);
        assert_eq!(cursor(p), Path::new("/root/a.log"));
        p.go_to("/new".into(), cx);
        p.set_mask("*.log".into(), cx);
        assert!(p.ready());
        assert_eq!(p.folder.path, Path::new("/root"));
        assert_eq!(cursor(p), Path::new("/root/a.log"));
        assert_eq!(p.entries.len(), 1);
        // A subsequent explicit navigation carries the applied filter.
        p.go_to("/new".into(), cx);
        assert!(p.selected_items().is_empty());
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.entries.len(), 1);
        assert!(p.on_parent());
        p.step(1, cx);
        assert_eq!(cursor(p), Path::new("/new/a.log"));
        p.mark(cx);
        p.set_mask("miss".into(), cx);
        assert!(p.current().is_none());
        assert!(!p.has_selection() && !p.has_single_selection() && !p.can_move());
        p.set_mask("*.log".into(), cx);
        assert!(p.marked.is_empty());
        p.history(false, cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(cursor(p), Path::new("/root/a.log"));
        assert_eq!(p.masks.len(), 2);
        p.set_mask("".into(), cx);
        p.set_options(
            PaneOptions {
                show_hidden: true,
                ..Default::default()
            },
            cx,
        );
        assert_eq!(p.entries.len(), 5);
        p.mark(cx);
        p.reload_selecting("/root/beta".into(), cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(cursor(p), Path::new("/root/beta"));
        assert_eq!(p.selected_items()[0].path, Path::new("/root/a.log"));
        assert_eq!(p.history_target(true), Some(1));
    });
    other.update(cx, |p, _| {
        assert!(p.mask.is_empty() && p.masks.is_empty());
        assert_eq!(p.entries.len(), 4);
    });
    assert_eq!(source.0.load(Ordering::Relaxed), 5);
}

#[gpui_kit::test]
async fn inline_filter_previews_names_and_keeps_only_committed_masks(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt;
    let source = Arc::new(Source::default());
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            let location = root(source.clone());
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(location, PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(isize::MAX, cx);
        p.mark_all(cx);
    });
    let act = |cx: &mut TestAppContext, action: fn(&mut gpui_kit::Window, &mut gpui_kit::App)| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    act(cx, |win, cx| win.click("filter", cx));
    act(cx, |win, cx| {
        assert!(!win.has_active_dialog(cx));
        assert_eq!(win.find("filter-mask").focused(), Some(true));
        win.input("О", cx);
    });
    pane.update(cx, |p, _| {
        assert_eq!(p.entries.len(), 1);
        assert!(p.filter_mode().partial);
        assert!(p.masks.is_empty());
    });
    act(cx, |win, cx| win.within("filter-mask").click("clean", cx));
    pane.update(cx, |p, _| {
        assert!(p.filter().is_empty());
        assert_eq!(p.entries.len(), 4);
    });
    act(cx, |win, cx| {
        assert_eq!(win.find("filter-mask").value(), Some(""));
        assert_eq!(win.find("filter-mask").focused(), Some(true));
        win.input("ОТ*?.txt", cx);
    });
    pane.update(cx, |p, _| {
        assert_eq!(p.entries.len(), 1);
        assert_eq!(cursor(p), Path::new("/root/отчёт1.TXT"));
        assert!(p.marked.contains(cursor(p)));
        assert!(p.masks.is_empty());
    });
    act(cx, |win, cx| win.press("enter", cx));
    pane.update(cx, |p, _| {
        assert_eq!(p.masks.len(), 1);
        assert_eq!(p.masks[0].0.as_ref(), "ОТ*?.txt");
        assert_eq!(p.masks[0].1, crate::FilterMode::default());
        assert_eq!(p.selected_items().len(), 1);
    });
    act(cx, |win, cx| {
        assert_eq!(win.find("filter-mask").value(), Some("ОТ*?.txt"));
        assert_ne!(win.find("filter-mask").focused(), Some(true));
        win.click("clear-filter", cx);
    });
    pane.update(cx, |p, _| {
        assert_eq!(p.entries.len(), 4);
        assert_eq!(p.selected_items().len(), 1);
        assert!(p.marked.contains(cursor(p)));
    });
    act(cx, |win, cx| {
        assert!(win.try_find("filter-mask").is_none());
        win.click("filter", cx);
    });
    act(cx, |win, cx| win.click("filter-history", cx));
    act(cx, |win, cx| {
        win.press("down", cx);
        win.press("enter", cx);
    });
    pane.update(cx, |p, _| assert_eq!(p.entries.len(), 1));
    act(cx, |win, cx| {
        assert_eq!(win.find("filter-mask").value(), Some("ОТ*?.txt"));
        assert_eq!(win.find("filter-mask").focused(), Some(true));
        win.press("escape", cx);
    });
    pane.update(cx, |p, _| {
        assert!(p.mask.is_empty());
        assert!(p.filter_bar.is_none());
        assert_eq!(p.entries.len(), 4);
    });
    pane.update(cx, |p, cx| p.set_filter("О", cx));
    act(cx, |win, cx| win.click("filter-exact", cx));
    pane.update(cx, |p, _| {
        assert!(p.entries.is_empty());
        assert_eq!(p.filter_mode(), crate::FilterMode::EXACT);
    });
    act(cx, |win, cx| win.click("filter-regex", cx));
    pane.update(cx, |p, _| {
        assert!(p.filter_mode().regex);
        assert_eq!(p.entries.len(), 1);
    });
    pane.update(cx, |p, cx| p.set_filter("a*", cx));
    act(cx, |win, cx| {
        assert_eq!(win.find("filter-mask").value(), Some("a*"));
        win.click("filter-mask", cx);
    });
    act(cx, |win, cx| win.press("ctrl-f12", cx));
    act(cx, |win, cx| win.input("b*", cx));
    pane.update(cx, |p, _| assert_eq!(p.filter(), "b*"));
    act(cx, |win, cx| win.press("ctrl-f10", cx));
    pane.update(cx, |p, _| {
        assert!(p.mask.is_empty());
        assert!(p.filter_bar.is_none());
    });
    cx.set_platform_info(gpui_kit::PlatformInfo {
        os: gpui_kit::OperatingSystem::Mac,
        target: gpui_kit::PlatformTarget::Native,
    });
    pane.update(cx, |p, cx| p.set_filter("a*", cx));
    act(cx, |win, cx| win.click("filter-mask", cx));
    act(cx, |win, cx| win.press("cmd-f12", cx));
    act(cx, |win, cx| win.input("c*", cx));
    pane.update(cx, |p, _| assert_eq!(p.filter(), "c*"));
    act(cx, |win, cx| win.press("cmd-f10", cx));
    pane.update(cx, |p, _| {
        assert!(p.filter().is_empty());
        assert!(p.filter_bar.is_none());
    });
    assert_eq!(source.0.load(Ordering::Relaxed), 1);
}

#[gpui_kit::test]
fn branch_read_is_cancellable_and_reports_inaccessible_directories(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.toggle_branch_view(cx);
        assert!(p.can_interrupt_navigation());
        p.toggle_branch_view(cx);
        assert!(!p.can_interrupt_navigation());
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert_eq!(p.branch, None);
        p.toggle_branch_view(cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.branch, Some(1));
        assert!(p.entries.iter().all(|e| e.kind == Kind::File));
    });
}
