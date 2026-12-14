use super::{Arc, Layout, LocalFiles, Location, SavedGroup, Workspace, windows};
use gpui_kit::{AppContext, TestAppContext};
use itinavis_files_ui::{FileDesign, FileLayout};

async fn close_pair(cx: &mut TestAppContext, empty_first: bool) {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let child = root.path.join("second");
    std::fs::create_dir(&child).unwrap();
    let (main, empty) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = root.clone();
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    let (other, real) = cx
        .update(|cx| Workspace::workspace_window(root.at(child.clone()), cx))
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        real.update(cx, |w, cx| {
            w.update_pane(cx, |p, cx| {
                p.set_design(Some(FileDesign::Finder), cx);
                p.set_layout(FileLayout::Gallery, cx);
            });
        });
    });
    cx.update_window(main, |_, win, cx| {
        empty.update(cx, |w, cx| {
            w.close_group(0, win, cx);
            assert!(w.files.is_empty());
            w.save_layout(cx);
        });
    })
    .unwrap();
    let saved = windows::read_layout().unwrap();
    assert!(saved.groups.is_empty());
    assert_eq!(saved.others.len(), 1);
    let mut order = [(main, empty), (other, real)];
    if !empty_first {
        order.reverse();
    }
    for (window, workspace) in order {
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| w.finish_layout(cx));
            win.remove_window();
        })
        .unwrap();
        drop(workspace);
        cx.run_until_parked();
    }
    let mut saved = windows::read_layout().unwrap();
    assert!(saved.groups.is_empty());
    assert_eq!(saved.others.len(), 1);
    assert_eq!(
        saved.others[0].groups[&0].tabs[0].path.as_ref(),
        Some(&child)
    );

    let (window, reopened) = cx
        .update(|cx| {
            let folder = root.clone();
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        reopened.update(cx, |w, cx| {
            assert!(w.restored && w.files.is_empty() && w.groups.is_empty());
            assert!(w.ratios.is_empty() && w.recent.is_empty());
            assert_eq!(w.layout, Layout::Pane(0));
            assert_eq!(w.active, 0);
            let others = Workspace::other_workspaces(cx);
            assert_eq!(others.len(), 1);
            assert_eq!(
                others[0].read(cx).active_pane(cx).design_override(),
                Some(FileDesign::Finder)
            );
            assert_eq!(
                others[0].read(cx).active_pane(cx).layout(),
                FileLayout::Gallery
            );
            assert_eq!(others[0].read(cx).active_pane(cx).folder().path, child);

            // A launch folder populates the empty primary only. Do not mutate
            // the process-wide CLI state in a test.
            saved.use_launch_folder();
            assert!(saved.valid());
            w.install_layout(saved, false, win, cx);
            assert_eq!(w.files.len(), 1);
            assert_eq!(w.active_pane(cx).folder().path, root.path);
            assert_eq!(others[0].read(cx).active_pane(cx).folder().path, child);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
async fn closing_empty_primary_first_keeps_the_other_window(cx: &mut TestAppContext) {
    close_pair(cx, true).await;
}

#[gpui_kit::test]
async fn closing_empty_primary_last_keeps_the_other_window(cx: &mut TestAppContext) {
    close_pair(cx, false).await;
}

#[gpui_kit::test]
async fn only_a_canonical_empty_layout_is_valid(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (_, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::init_workspace(folder, true, true, win, cx))
            })
        })
        .await
        .unwrap();
    let mut saved = cx.update(|cx| workspace.read(cx).snapshot(cx));
    assert!(saved.valid());
    saved.active = 1;
    assert!(!saved.valid());
    saved.active = 0;
    saved.layout = Layout::Pane(1);
    assert!(!saved.valid());
    saved.layout = Layout::Pane(0);
    saved.ratios.insert(0, 0.3);
    assert!(!saved.valid());
    saved.ratios.clear();
    saved.groups.insert(
        0,
        SavedGroup {
            selected: 0,
            tabs: Vec::new(),
        },
    );
    assert!(!saved.valid());
}
