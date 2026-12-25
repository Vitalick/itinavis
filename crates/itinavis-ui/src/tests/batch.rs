use super::{Workspace, bind_keys};
use gpui_kit::{AppContext, TestAppContext, component::WindowExt, px, size, test::TestWindowExt};
use itinavis::label;
use itinavis_files::{LocalFiles, Location};
use std::{fs, sync::Arc};

fn check_control_groups(win: &mut gpui_kit::Window, wide: bool) {
    let [name, ext, search, counter] = [
        "batch-name-group",
        "batch-extension-group",
        "batch-search-group",
        "batch-counter-group",
    ]
    .map(|id| win.find(id).bounds());
    let controls = win.find("batch-controls").bounds();
    assert!(win.find("batch-presets").bounds().bottom() <= controls.top());
    assert!(win.find("batch-list").bounds().bottom() <= controls.top());
    assert!(name.right() < ext.left() && search.right() < counter.left());
    assert_eq!(name.top(), ext.top());
    assert_eq!(search.top(), counter.top());
    if wide {
        assert!(ext.right() < search.left());
        assert_eq!(name.top(), search.top());
        assert_eq!(ext.bottom(), counter.bottom());
        assert!(ext.bottom() <= controls.bottom());
    } else {
        assert!(name.bottom() < search.top());
    }
    let inside = |group: gpui_kit::Bounds<gpui_kit::Pixels>,
                  item: gpui_kit::Bounds<gpui_kit::Pixels>| {
        assert!(
            item.size.width >= px(30.) && item.size.height >= px(14.),
            "{item:?}"
        );
        assert!(
            item.left() >= group.left()
                && item.right() <= group.right()
                && item.top() >= group.top()
                && item.bottom() <= group.bottom(),
            "control {item:?} outside section {group:?}"
        );
    };
    for (group, fields) in [
        (
            name,
            &[
                "batch.mask.name",
                "batch.mask.tokens",
                "batch.mask.range",
                "batch-properties",
            ][..],
        ),
        (ext, &["batch.mask.ext"][..]),
        (
            search,
            &[
                "batch.replace.find",
                "batch.replace.with",
                "batch-case",
                "batch.replace.first",
                "batch.replace.with_ext",
                "batch.replace.substitute",
            ][..],
        ),
        (
            counter,
            &[
                "batch.counter.start",
                "batch.counter.step",
                "batch.counter.digits",
            ][..],
        ),
    ] {
        for &id in fields {
            inside(group, win.find(id).bounds());
        }
    }
    for token in ["[N]", "[YMD]", "[hms]", "[C]"] {
        inside(name, win.find((token, 0usize)).bounds());
    }
    for token in ["[E]", "[E1-3]", "[C]"] {
        inside(ext, win.find((token, 1usize)).bounds());
    }
    for (button, menu) in [("[N]", "batch.mask.range"), ("[hms]", "batch-properties")] {
        let token = win.find((button, 0usize)).bounds();
        let dropdown = win.find(menu).bounds();
        assert_eq!(token.left(), dropdown.left());
        assert_eq!(token.right(), dropdown.right());
    }
    for (above, below) in [
        ("batch.replace.find", "batch.replace.with"),
        ("batch.counter.start", "batch.counter.step"),
        ("batch.counter.step", "batch.counter.digits"),
    ] {
        let upper = win.find(above).bounds();
        let lower = win.find(below).bounds();
        assert_eq!(upper.left(), lower.left());
        assert!(upper.bottom() < lower.top());
    }
}

#[gpui_kit::test]
async fn ctrl_m_keeps_the_split_and_aligns_preview_cells_in_both_themes(cx: &mut TestAppContext) {
    use crate::SplitAxis;
    use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
    use gpui_kit::{ScrollDelta, point};

    let dir = tempfile::tempdir().unwrap();
    for name in ["a.txt", "a_much_longer_name_for_the_second_document.yaml"] {
        fs::write(dir.path().join(name), name).unwrap();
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
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(2460.), px(970.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        workspace.update(cx, |w, cx| w.split(SplitAxis::Columns, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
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
        win.click(("[C]", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("batch.mask.name").value(), Some("[N]"));
        assert!(win.find("batch.mask.ext").value().unwrap().contains("[C]"));
        win.click("batch-reset", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for (mode, full) in [(ThemeMode::Light, false), (ThemeMode::Dark, true)] {
        cx.update_window(window, |_, win, cx| {
            Theme::change(mode, Some(win), cx);
            win.render_frame(cx);
            check_control_groups(win, true);
            let w = workspace.read(cx);
            assert_eq!(w.active_pane(cx).activity_expanded(cx), full);
            let preview = win.find("batch-preview").bounds();
            assert_eq!(preview.size.width > px(1500.), full);
            assert!(preview.size.height > px(100.));
            let head = win.find("batch-head").bounds();
            let scale = win.scale_factor();
            let quads = win.painted_quads();
            let edge = cx.theme().table_row_border;
            let fill = cx
                .theme()
                .table_head
                .blend(edge.opacity(if cx.theme().is_dark() { 0.54 } else { 0.40 }))
                .opacity(0.84);
            assert!(
                quads
                    .iter()
                    .any(|q| q.bounds.contains(&head.scale(scale).center())
                        && q.background.as_solid() == Some(fill))
            );
            for i in 0..6usize {
                let column = win.find(("batch-col", i)).bounds();
                for row in 0..2usize {
                    let cell = win.find(("batch-cell", row * 6 + i)).bounds();
                    assert!(cell.size.width > px(36.));
                    assert_eq!(cell.left(), column.left(), "row {row}, column {i}");
                    assert_eq!(cell.right(), column.right(), "row {row}, column {i}");
                }
            }
            assert!(win.try_find("batch-expand").is_none());
            win.press("ctrl-shift-enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.simulate_window_resize(window, size(px(1060.), px(720.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!workspace.read(cx).active_pane(cx).activity_expanded(cx));
        check_control_groups(win, false);
        let preview = win.find("batch-preview").bounds();
        assert!(preview.size.width < px(550.));
        assert!(preview.size.height > px(80.));
        assert!(win.find(("batch-col", 2usize)).bounds().right() <= preview.right());
        assert!(win.find("batch-run").visible());
        win.scroll(
            "batch-columns",
            ScrollDelta::Pixels(point(px(-4096.), px(0.))),
            cx,
        );
        win.render_frame(cx);
        let last = win.find(("batch-col", 5usize)).bounds();
        assert!(
            (last.right() - preview.right()).abs() <= px(1.),
            "{last:?} {preview:?}"
        );
        assert_eq!(
            last.left(),
            win.find(("batch-cell", 5usize)).bounds().left()
        );
    })
    .unwrap();
}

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
    for (id, text) in [
        ("batch.replace.find", "dscf????"),
        ("batch.replace.with", "photo"),
    ] {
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
        assert_eq!(win.find("batch.replace.find").value(), Some("dscf????"));
        assert_eq!(win.find("batch.replace.with").value(), Some("photo"));
        assert_eq!(win.find("batch-run").disabled(), Some(true));
        win.click("batch-run", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!dir.path().join("photo.jpg").exists());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("batch.replace.find", cx);
        win.render_frame(cx);
        win.press(super::SELECT_ALL_TEXT, cx);
        win.input("dscf", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("batch.replace.find").value(), Some("dscf"));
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
        assert_eq!(pane.activity_caption(cx), Some(label("batch.title")));
        assert_eq!(
            pane.activity_origin(cx),
            Some(w.files[&source].pane.entity_id())
        );
        assert!(!win.has_active_dialog(cx));
        assert_eq!(win.find("batch.mask.name").focused(), Some(true));
        assert_eq!(win.find("batch.mask.name").value(), Some("[N]"));
        assert_eq!(win.find("batch.mask.ext").value(), Some("[E]"));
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
