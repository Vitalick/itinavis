mod negative;

use super::{Status, wait_for, workspace};
use gpui_kit::{AppContext, TestAppContext, component::WindowExt, test::TestWindowExt};
use itinavis::Axis;
use itinavis_files::{LocalFiles, Location};
use std::{fs, path::Path, sync::Arc};

#[gpui_kit::test]
async fn file_drag_targets_the_partially_visible_tab(cx: &mut TestAppContext) {
    use gpui_kit::{ScrollDelta, point, px, size};
    let temp = tempfile::tempdir().unwrap();
    let source = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let folder = source.at(temp.path().join("target"));
    fs::create_dir(&folder.path).unwrap();
    let file = temp.path().join("partial.txt");
    fs::write(&file, "payload").unwrap();
    let (window, w) = workspace(cx, &source).await;
    cx.simulate_window_resize(window, size(px(820.), px(640.)));
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.settings.show_tabs = true;
            w.create_tab(0, Some(folder.clone()), win, cx);
            for _ in 0..8 {
                w.create_tab(w.active, Some(source.clone()), win, cx);
            }
            w.select_tab(0, win, cx);
        })
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let left = win.find(("tab", 0usize)).bounds().left();
        let delta = win.find(("tab", 1usize)).bounds().left() - left + px(35.);
        win.scroll(
            ("strip", 0usize),
            ScrollDelta::Pixels(point(px(0.), -delta)),
            cx,
        );
        win.render_frame(cx);
        let partial = win.find(("tab", 1usize)).bounds();
        assert!(partial.left() < left && partial.right() > left);
        let start = win.find(Arc::<Path>::from(file)).bounds().center();
        win.drag(start, point(left + px(8.), partial.center().y), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("tx-path").value(), folder.path.to_str());
        win.press("escape", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn file_drag_targets_inactive_tabs_and_both_pane_axes(cx: &mut TestAppContext) {
    for axis in [Axis::Columns, Axis::Rows] {
        let temp = tempfile::tempdir().unwrap();
        let loc = |name: &str| {
            let path = temp.path().join(name);
            fs::create_dir(&path).unwrap();
            Location {
                source: Arc::new(LocalFiles),
                path,
            }
        };
        let source = loc("from");
        let visible = loc("visible");
        let hidden = loc("behind");
        let other = loc("other");
        for name in ["a.txt", "b.txt", "c.txt"] {
            fs::write(source.path.join(name), name).unwrap();
        }
        let nested = source.path.join("folder");
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("child.txt"), "payload").unwrap();
        let (window, w) = workspace(cx, &source).await;
        let (same, peer, across) = cx
            .update_window(window, |_, win, cx| {
                w.update(cx, |w, cx| {
                    w.settings.show_tabs = true;
                    w.settings.tab_bar.hide_single = false;
                    w.files[&0]
                        .pane
                        .update(cx, |pane, cx| pane.set_brief(axis == Axis::Rows, cx));
                    w.create_tab(0, Some(hidden.clone()), win, cx);
                    let same = w.active;
                    let peer = w.split_leaf(0, axis);
                    w.add_files(peer, visible.clone(), win, cx);
                    w.create_tab(peer, Some(other.clone()), win, cx);
                    let across = w.active;
                    w.select_tab(peer, win, cx);
                    w.select_tab(0, win, cx);
                    (same, peer, across)
                })
            })
            .unwrap();
        cx.run_until_parked();
        let row = |name: &str| Arc::<Path>::from(source.path.join(name));
        for (i, (dest, key)) in [
            (&visible, ("body", peer)),
            (&hidden, ("tab", same)),
            (&other, ("tab", across)),
        ]
        .into_iter()
        .enumerate()
        {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let start = win.find(row("a.txt")).bounds().center();
                let end = win.find(key).bounds().center();
                win.drag(start, end, cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(
                    win.has_active_dialog(cx),
                    "no confirmation for {axis:?} {key:?}"
                );
                assert_eq!(win.find("tx-path").value(), dest.path.to_str());
                assert_eq!(win.find("tx-name").value(), Some("a.txt"));
                win.press("enter", cx);
            })
            .unwrap();
            wait_for(cx, &w, |w| {
                w.transfers.jobs.len() == i + 1
                    && w.transfers
                        .jobs
                        .iter()
                        .all(|job| matches!(job.state, Status::Done))
            });
            assert_eq!(fs::read(dest.path.join("a.txt")).unwrap(), b"a.txt");
            assert!(source.path.join("a.txt").is_file());
        }
        // Dragging a different row does not silently send the marked files.
        for name in ["a.txt", "b.txt"] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.click(row(name), cx);
                win.press("space", cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        let selected = cx.update(|cx| w.read(cx).active_pane(cx).selected_items());
        assert_eq!(selected.len(), 2);
        let jobs = cx.update(|cx| w.read(cx).transfers.jobs.len());
        for (name, dest, key) in [
            ("c.txt", &hidden, ("tab", same)),
            ("a.txt", &visible, ("body", peer)),
            ("a.txt", &hidden, ("tab", same)),
            ("a.txt", &other, ("tab", across)),
        ] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let start = win.find(row(name)).bounds().center();
                let end = win.find(key).bounds().center();
                win.drag(start, end, cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(win.find("tx-path").value(), dest.path.to_str());
                assert_eq!(win.find(("tx-entry", 0usize)).label(), Some(name));
                if name == "a.txt" {
                    assert_eq!(win.find(("tx-entry", 1usize)).label(), Some("b.txt"));
                    assert!(win.try_find(("tx-entry", 2usize)).is_none());
                } else {
                    assert!(win.try_find(("tx-entry", 1usize)).is_none());
                }
                win.press("escape", cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                assert!(!win.has_active_dialog(cx));
                assert_eq!(w.read(cx).transfers.jobs.len(), jobs);
            })
            .unwrap();
            assert_eq!(fs::read_dir(&dest.path).unwrap().count(), 1);
            assert_eq!(fs::read(dest.path.join("a.txt")).unwrap(), b"a.txt");
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let start = win.find(row("folder")).bounds().center();
            let end = win.find(("body", peer)).bounds().center();
            win.drag(start, end, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("tx-name").value(), Some("folder"));
            win.press("enter", cx);
        })
        .unwrap();
        wait_for(cx, &w, |w| {
            w.transfers.jobs.len() == 4
                && w.transfers
                    .jobs
                    .iter()
                    .all(|job| matches!(job.state, Status::Done))
        });
        assert_eq!(
            fs::read(visible.path.join("folder/child.txt")).unwrap(),
            b"payload"
        );
        assert!(nested.join("child.txt").exists());
    }
}

#[gpui_kit::test]
async fn file_drag_across_named_connections_never_reads_server_bytes(cx: &mut TestAppContext) {
    use crate::remote::Live;
    use itinavis_files::{Entry, FileSource};
    use std::{
        io,
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
    };

    struct Backend(Arc<AtomicUsize>);
    struct NoDownload;
    impl io::Read for NoDownload {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("unexpected client download"))
        }
    }
    impl FileSource for Backend {
        fn is_remote(&self) -> bool {
            true
        }
        fn transfer_endpoint(&self) -> Option<(&str, u16)> {
            Some(("test.invalid", 22))
        }
        fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
            LocalFiles.list(path)
        }
        fn transfer_info(&self, path: &Path) -> io::Result<Option<Entry>> {
            LocalFiles.transfer_info(path)
        }
        fn is_link(&self, path: &Path) -> io::Result<bool> {
            LocalFiles.is_link(path)
        }
        fn set_file_info(
            &self,
            path: &Path,
            info: &itinavis_files::EntryMetadata,
            time: bool,
            attrs: bool,
        ) -> io::Result<()> {
            LocalFiles.set_file_info(path, info, time, attrs)
        }
        fn open(&self, _: &Path) -> io::Result<Box<dyn io::Read + Send>> {
            Ok(Box::new(NoDownload))
        }
        fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
            LocalFiles.rename_new(from, to)
        }
        fn copy_from_session(
            &self,
            source: &dyn FileSource,
            from: &Path,
            to: &Path,
            progress: &mut dyn FnMut(u64) -> io::Result<()>,
        ) -> io::Result<bool> {
            assert_eq!(source.transfer_endpoint(), self.transfer_endpoint());
            progress(fs::copy(from, to)?)?;
            self.0.fetch_add(1, Relaxed);
            Ok(true)
        }
    }
    let count = Arc::new(AtomicUsize::new(0));
    let temp = tempfile::tempdir().unwrap();
    let folder = |name: &str| {
        let path = temp.path().join(name);
        fs::create_dir(&path).unwrap();
        Location {
            path,
            source: Arc::new(Backend(count.clone())),
        }
    };
    let src = folder("src");
    let dst = folder("dst");
    let file = src.path.join("input.txt");
    fs::write(&file, b"server-only").unwrap();
    let (window, w) = workspace(cx, &src).await;
    let id = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                w.settings.show_tabs = true;
                w.settings.transfer.verify = false;
                w.files.get_mut(&0).unwrap().session = Some(Live::for_test("develop", src.clone()));
                w.create_tab(0, Some(dst.clone()), win, cx);
                let id = w.active;
                let slot = w.files.get_mut(&id).unwrap();
                slot.session = Some(Live::for_test("other connection", dst.clone()));
                slot.title = Some("upload".into());
                w.select_tab(0, win, cx);
                id
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let start = win
            .find(Arc::<Path>::from(file.as_path()))
            .bounds()
            .center();
        let end = win.find(("tab", id)).bounds().center();
        win.drag(start, end, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            win.find("tx-source")
                .label()
                .unwrap()
                .starts_with("develop")
        );
        assert_eq!(win.find("tx-destination").label(), Some("upload"));
        win.press("enter", cx);
        assert!(!win.has_active_dialog(cx), "review did not submit");
    })
    .unwrap();
    wait_for(cx, &w, |w| {
        !w.transfers.jobs.is_empty() && !w.transfers.busy()
    });
    assert_eq!(count.load(Relaxed), 1);
    assert_eq!(
        fs::read(dst.path.join("input.txt")).unwrap(),
        b"server-only"
    );
    assert_eq!(fs::read(file).unwrap(), b"server-only");
}
