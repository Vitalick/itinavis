use super::{Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, component::WindowExt, px, size, test::TestWindowExt};
use itinavis::label;
use itinavis_files::{LocalFiles, Location};
use std::{fs, sync::Arc};

#[gpui_kit::test]
async fn ctrl_m_replaces_text_in_names_only_and_rejects_collisions(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    for name in ["DSCF0295.jpg", "DSCF0301.jpg"] {
        fs::write(dir.path().join(name), name).unwrap();
    }
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, _workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1280.), px(760.)));
    cx.run_until_parked();
    for key in ["down", "ctrl-a", "ctrl-m"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    for (id, text) in [("batch_find", "dscf????"), ("batch_replace", "photo")] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find(id).visible());
            assert!(win.find(id).bounds().size.height > px(12.));
            win.click(id, cx);
            win.render_frame(cx);
            assert_eq!(win.find(id).focused(), Some(true), "{id}");
            win.input(text, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("batch_find").value(), Some("dscf????"));
        assert_eq!(win.find("batch_replace").value(), Some("photo"));
        assert_eq!(win.find("batch-run").disabled(), Some(true));
        win.click("batch-run", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!dir.path().join("photo.jpg").exists());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("batch_find", cx);
        win.render_frame(cx);
        win.press("ctrl-a", cx);
        win.input("dscf", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("batch_find").value(), Some("dscf"));
        win.click("batch-run", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for suffix in ["0295", "0301"] {
        let path = dir.path().join(format!("photo{suffix}.jpg"));
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            format!("DSCF{suffix}.jpg")
        );
    }
}

#[gpui_kit::test]
async fn ctrl_m_previews_renames_and_undoes_in_its_own_tab(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let photos = [
        ("img01.jpg", "photo_1.jpg", "first"),
        ("img02.png", "photo_2.png", "second"),
    ];
    for (name, _, contents) in photos {
        fs::write(dir.path().join(name), contents).unwrap();
    }
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1440.), px(900.)));
    cx.run_until_parked();
    let (source, panes) = cx.update(|cx| {
        let w = workspace.read(cx);
        let panes: Vec<_> = w.files.values().map(|slot| slot.pane.clone()).collect();
        (w.active, panes)
    });
    for key in ["down", "ctrl-a", "ctrl-m"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let w = workspace.read(cx);
        assert_ne!(w.active, source);
        let pane = w.active_pane(cx);
        assert!(pane.is_activity());
        assert_eq!(pane.activity_caption(cx), Some(label("batch_title")));
        assert_eq!(
            pane.activity_origin(cx),
            Some(w.files[&source].pane.entity_id())
        );
        assert!(!win.has_active_dialog(cx));
        assert_eq!(win.find("batch_name").focused(), Some(true));
        assert_eq!(win.find("batch_name").value(), Some("[N]"));
        assert_eq!(win.find("batch_ext").value(), Some("[E]"));
        // The initial focus and selection must let typing replace [N] directly.
        win.input("photo_[C]", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for (original, renamed, _) in photos {
        assert!(dir.path().join(original).exists());
        assert!(!dir.path().join(renamed).exists());
    }
    for button in ["batch-run", "batch-undo", "batch-close"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx));
            assert!(win.find(button).visible());
            win.click(button, cx);
        })
        .unwrap();
        cx.run_until_parked();
        if button == "batch-close" {
            break;
        }
        for (original, renamed, contents) in photos {
            let (present, absent) = if button == "batch-run" {
                (renamed, original)
            } else {
                (original, renamed)
            };
            let path = dir.path().join(present);
            assert_eq!(fs::read_to_string(&path).unwrap(), contents);
            assert!(!dir.path().join(absent).exists());
            // Search the existing listings without initiating another reload.
            for pane in &panes {
                cx.update(|cx| {
                    pane.update(cx, |p, cx| {
                        assert!(p.ready());
                        p.find(present.to_owned(), None, cx);
                        assert_eq!(p.selected_file_path(), Some(path.as_path()));
                    });
                });
            }
        }
    }
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.active, source);
        assert_eq!(w.files.len(), panes.len());
        assert!(!w.active_pane(cx).is_activity());
    });
}
