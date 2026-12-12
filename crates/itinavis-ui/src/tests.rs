use super::{Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use itinavis_files_ui::PaneEvent;
use std::{cell::Cell, path::PathBuf, rc::Rc, sync::Arc};

#[gpui_kit::test]
async fn keyboard_navigation_updates_selection_and_toggles_preview(cx: &mut TestAppContext) {
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |window, cx| {
                cx.new(|cx| Workspace::new(folder, window, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();

    let pane = cx.update(|cx| workspace.read(cx).files[&0].pane.clone());
    let changes = Rc::new(Cell::new(0));
    let count = changes.clone();
    let _events = cx.update(|cx| {
        cx.subscribe(&pane, move |_, event, _| {
            if matches!(event, PaneEvent::Selection) {
                count.set(count.get() + 1);
            }
        })
    });
    let press = |key, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        })
        .unwrap()
    };
    press("up", cx);
    assert_eq!(changes.get(), 0);
    press("down", cx);
    assert_eq!(changes.get(), 1);
    press("ctrl-q", cx);
    cx.update(|cx| assert!(workspace.read(cx).preview.is_some()));
    press("escape", cx);
    cx.update(|cx| assert!(workspace.read(cx).preview.is_none()));
    press("f5", cx);
    cx.update(|cx| assert!(workspace.read(cx).destination(cx).is_none()));
    press("ctrl-t", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).files.len(), 2));
    press("tab", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).active, 0));
    press("ctrl-w", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).files.len(), 1));
}

#[gpui_kit::test]
async fn copy_to_neighbor_and_inspect_operations(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("dest");
    std::fs::create_dir(&dest).unwrap();
    std::fs::write(temp.path().join("sample.txt"), b"file contents").unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let press = |key, cx: &mut TestAppContext| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
        if key == "f5" {
            // Transfers use dedicated threads outside the simulated GPUI executor.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while cx.update(|cx| workspace.read(cx).transfers.busy()) {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(5));
                cx.run_until_parked();
            }
        }
    };
    cx.update(|cx| assert_eq!(workspace.read(cx).files.len(), 1));
    press("space", cx);
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).active_pane(cx).current().unwrap().size,
            Some(0)
        )
    });
    cx.update(|cx| {
        workspace.update(cx, |w, cx| {
            w.update_pane(cx, |p, cx| p.find("SAMPLE".into(), Some(10), cx));
            assert_eq!(
                w.active_pane(cx).selected_file_path(),
                Some(temp.path().join("sample.txt").as_path())
            );
        })
    });
    press("home", cx);
    press("ctrl-t", cx);
    press("enter", cx);
    press("tab", cx);
    press("down", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).destination(cx).unwrap().path, dest));
    press("ctrl-q", cx);
    press("f5", cx);
    assert!(!dest.join("sample.txt").exists());
    press("escape", cx);
    press("f5", cx);
    assert_eq!(
        std::fs::read(dest.join("sample.txt")).unwrap(),
        b"file contents"
    );
    press("ctrl-j", cx);
    cx.update(|cx| workspace.update(cx, |w, cx| assert!(w.operations_panel(cx).is_some())));
    press("escape", cx);
    cx.update(|cx| workspace.update(cx, |w, cx| assert!(w.operations_panel(cx).is_none())));
    std::fs::write(dest.join("sample.txt"), b"keep").unwrap();
    press("f5", cx);
    assert_eq!(std::fs::read(dest.join("sample.txt")).unwrap(), b"keep");
    press("home", cx);
    press("ctrl-shift-s", cx);
    cx.update(|cx| {
        let pane = workspace.read(cx).active_pane(cx);
        assert!(pane.map_open());
        assert_eq!(pane.current().unwrap().size, Some(4));
    });
    press("escape", cx);
    cx.update(|cx| assert!(!workspace.read(cx).active_pane(cx).map_open()));
    press("ctrl-down", cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.input("cd dest", cx);
    })
    .unwrap();
    press("enter", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).active_pane(cx).folder().path, dest));
    press("alt-left", cx);
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).active_pane(cx).folder().path,
            temp.path()
        )
    });
    press("alt-right", cx);
    cx.update(|cx| assert_eq!(workspace.read(cx).active_pane(cx).folder().path, dest));
    press("backspace", cx);
    press("f7", cx);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.input("documents", cx);
    })
    .unwrap();
    press("enter", cx);
    assert!(temp.path().join("documents").is_dir());
    press("ctrl-n", cx);
    press("escape", cx);
}

#[gpui_kit::test]
async fn quick_preview_uses_the_same_handler_for_remote_and_local(cx: &mut TestAppContext) {
    use itinavis_files::{Entry, FileSource, Kind};
    use itinavis_viewer::{PREVIEW_LIMIT, PreviewHandler, Viewer};
    use std::{
        io::{self, Read},
        path::Path,
        sync::Mutex,
    };

    struct Remote(Vec<u8>);
    impl FileSource for Remote {
        fn is_remote(&self) -> bool {
            true
        }
        fn list(&self, folder: &Path) -> io::Result<Vec<Entry>> {
            Ok(vec![Entry {
                path: folder.join("отчёт.demo"),
                kind: Kind::File,
                size: Some(self.0.len() as u64),
            }])
        }
        fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
            assert_eq!(path, Path::new("/remote/отчёт.demo"));
            Ok(Box::new(io::Cursor::new(self.0.clone())))
        }
    }

    #[derive(Default, Clone)]
    struct Probe(Arc<Mutex<Vec<Vec<u8>>>>);
    impl PreviewHandler for Probe {
        fn preview(&self, path: &Path, prefix: &[u8], truncated: bool) -> Option<(String, String)> {
            assert_eq!(path.file_name().unwrap(), "отчёт.demo");
            assert!(truncated);
            self.0.lock().unwrap().push(prefix.to_vec());
            Some(("Demo".into(), "preview".into()))
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let bytes = "Общий просмотр".repeat(2048).into_bytes();
    std::fs::write(temp.path().join("отчёт.demo"), &bytes).unwrap();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let remote = Location {
        source: Arc::new(Remote(bytes.clone())),
        path: "/remote".into(),
    };
    let probe = Probe::default();
    let mut viewer = Viewer::default();
    viewer.register(probe.clone());
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| {
                    let mut w = Workspace::new(local, win, cx);
                    w.viewer = Arc::new(viewer);
                    let id = w.split_leaf(0, super::SplitAxis::Columns);
                    w.add_files(id, remote, cx);
                    w
                })
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    for key in ["ctrl-q", "escape", "tab", "ctrl-q", "escape"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert!(w.preview.is_none());
        assert!(w.active_pane(cx).folder().source.is_remote());
        assert_eq!(w.destination(cx).unwrap().path, temp.path());
    });
    let calls = probe.0.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], bytes[..PREVIEW_LIMIT]);
    assert_eq!(calls[0], calls[1]);
}
