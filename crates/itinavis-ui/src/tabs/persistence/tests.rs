use super::{
    Arc, Layout, LocalFiles, Location, SavedGroup, SavedLayout, Workspace, settings, windows,
};
use gpui_kit::{AppContext, TestAppContext};
use itinavis_files_ui::{FileDesign, FileLayout};

mod plugin_sidebar;

// Inspect the saved file itself so legacy-layout recovery cannot mask a bad write.
fn saved_desktop() -> SavedLayout {
    let path = settings::config_file("workspace.json").unwrap();
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[gpui_kit::test]
async fn archive_open_keeps_the_other_pane_active_and_restores_the_host_on_restart(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let host = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let file = host.at(dir.path().join("archive.zip"));
    let mut empty = [0; 22];
    empty[..4].copy_from_slice(b"PK\x05\x06");
    std::fs::write(&file.path, empty).unwrap();
    let (window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            let folder = host.clone();
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| w.split(crate::SplitAxis::Columns, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    let right = cx
        .update_window(window, |_, win, cx| {
            owner.update(cx, |w, cx| {
                let right = w.active;
                w.launch_file(file.clone(), false, win, cx);
                w.activate(0, cx);
                right
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            assert_eq!(w.active, 0);
            assert!(w.active_pane(cx).folder().same_location(&host));
            assert_eq!(w.files.len(), 2);
            let folder = w.files[&right].pane.read(cx).folder();
            assert!(folder.source.archive_file().unwrap().same_location(&file));
            let saved = w.snapshot(cx);
            assert!(saved.valid());
            assert_eq!(saved.groups.len(), 2);
            assert_eq!(
                saved.groups[&w.group(right)].tabs[0].path.as_ref(),
                Some(&host.path)
            );
            w.install_layout(saved, false, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = owner.read(cx);
        assert_eq!(w.groups.len(), 2);
        let restored = w
            .files
            .values()
            .find(|slot| slot.pane.read(cx).selected_file_path() == Some(file.path.as_path()))
            .unwrap();
        assert_eq!(restored.pane.read(cx).folder().path, host.path);
    });
}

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
    let saved = saved_desktop();
    assert_eq!(saved.groups[&0].tabs[0].path.as_ref(), Some(&child));
    assert!(saved.others.is_empty());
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
    let saved = saved_desktop();
    assert_eq!(saved.groups[&0].tabs[0].path.as_ref(), Some(&child));
    assert!(saved.others.is_empty());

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
    cx.update_window(window, |_, _, cx| {
        reopened.update(cx, |w, cx| {
            assert!(w.restored);
            assert!(Workspace::other_workspaces(cx).is_empty());
            assert_eq!(w.files.len(), 1);
            assert_eq!(
                w.active_pane(cx).design_override(),
                Some(FileDesign::Finder)
            );
            assert_eq!(w.active_pane(cx).layout(), FileLayout::Gallery);
            assert_eq!(w.active_pane(cx).folder().path, child);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
async fn search_saves_its_source_without_restoring_a_spurious_split(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let child = root.path.join("second");
    std::fs::create_dir(&child).unwrap();
    let (main, owner) = cx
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
    cx.update_window(main, |_, win, cx| {
        owner.update(cx, |w, cx| {
            w.create_tab(0, Some(root.at(child.clone())), win, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(main, |_, win, cx| {
        owner.update(cx, |w, cx| {
            w.update_pane(cx, |pane, cx| pane.search_files(win, cx))
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(main, |_, win, cx| {
        owner.update(cx, |w, cx| {
            assert!(w.active_pane(cx).is_search());
            let saved = w.snapshot(cx);
            assert!(saved.valid());
            assert_eq!(saved.groups[&0].selected, 1);
            assert_eq!(saved.groups[&0].tabs.len(), 2);
            assert_eq!(saved.groups[&0].tabs[1].path.as_ref(), Some(&child));
            w.move_tab(w.active, 0, None, crate::tabs::Placement::Right, win, cx);
            assert_eq!(w.groups.len(), 2);
            let saved = w.snapshot(cx);
            assert!(saved.valid());
            assert_eq!(saved.groups.len(), 1);
            assert_eq!(saved.layout, Layout::Pane(0));
            w.close_group(0, win, cx);
            let detached = w.snapshot(cx);
            assert!(detached.valid() && detached.groups.is_empty());
            assert!(
                saved
                    .with_desktop_windows([detached].into_iter())
                    .others
                    .is_empty()
            );
        });
    })
    .unwrap();
}

#[gpui_kit::test]
async fn closing_tabs_after_window_handoff_keeps_the_final_empty_snapshot(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (main, original) = cx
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
    let (other, owner) = cx
        .update(|cx| Workspace::workspace_window(root.clone(), cx))
        .await
        .unwrap();
    let (extra, blank) = cx
        .update(|cx| Workspace::open_native_window(root.clone(), None, None, true, cx))
        .await
        .unwrap();
    cx.run_until_parked();

    cx.update_window(other, |_, win, cx| {
        owner.update(cx, |w, cx| {
            for profile in [1, 2, 3] {
                w.create_tab(
                    w.active,
                    Some(crate::remote::channels::terminal_location()),
                    win,
                    cx,
                );
                w.files.get_mut(&w.active).unwrap().resume = Some(super::Resume::Server {
                    profile: Some(profile),
                    plugin: None,
                    terminal: true,
                    files: false,
                    folder: None,
                    caption: None,
                });
            }
            w.close_tab(0, win, cx);
        });
    })
    .unwrap();
    cx.update_window(main, |_, win, cx| {
        original.update(cx, |w, cx| w.finish_layout(cx));
        win.remove_window();
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(other, |_, win, cx| {
        owner.update(cx, |w, cx| {
            assert!(!w.secondary_window);
            assert_eq!(w.closed_windows.len(), 1);
            w.close_tab(w.active, win, cx);
            w.save_layout(cx);
        });
    })
    .unwrap();
    cx.update_window(extra, |_, win, cx| {
        blank.update(cx, |w, cx| w.finish_layout(cx));
        win.remove_window();
    })
    .unwrap();
    let partial = saved_desktop();
    assert!(partial.others.is_empty());
    let tabs = &partial.groups[&0].tabs;
    assert_eq!(tabs.len(), 2);
    for (profile, tab) in [1, 2].into_iter().zip(tabs) {
        assert!(
            matches!(tab.resume, Some(super::Resume::Server {profile: Some(id), ..}) if id == profile)
        );
    }

    let queued = owner.update(cx, |w, _| w.layout_writer.advance());
    cx.update_window(other, |_, win, cx| {
        owner.update(cx, |w, cx| {
            assert!(w.restore_layout(false, win, cx));
            assert_eq!(w.files.len(), 2);
            w.close_group(0, win, cx);
            assert!(w.request_exit(win, cx));
        });
        win.remove_window();
    })
    .unwrap();
    // Keep references alive and deliver stale work after the final close.
    original.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    queued
        .write(settings::config_file("workspace.json").unwrap(), partial)
        .unwrap();
    for _ in 0..2 {
        let saved = saved_desktop();
        assert!(saved.groups.is_empty() && saved.others.is_empty());
        let (window, workspace) = cx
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
            workspace.update(cx, |w, cx| {
                assert!(w.restored && w.files.is_empty() && w.groups.is_empty());
                assert_eq!(Workspace::other_layout_windows(cx).count(), 0);
                assert!(w.request_exit(win, cx));
            });
            win.remove_window();
        })
        .unwrap();
    }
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
async fn empty_drop_targets_are_live_only_and_legacy_blanks_are_ignored(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let root = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (main, owner) = cx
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
    cx.update_window(main, |_, win, cx| {
        owner.update(cx, |w, cx| w.new_window(None, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    let (first, blank) = cx.update(|cx| {
        owner.update(cx, |w, cx| {
            let others = Workspace::other_workspaces(cx);
            assert_eq!(others.len(), 1);
            assert!(others[0].read(cx).files.is_empty());
            w.save_layout(cx);
            (w.snapshot(cx), others[0].read(cx).snapshot(cx))
        })
    });
    assert!(saved_desktop().others.is_empty());

    cx.update_window(main, |_, win, cx| {
        owner.update(cx, |w, cx| {
            w.close_group(0, win, cx);
            w.save_layout(cx);
        });
    })
    .unwrap();
    let mut saved = saved_desktop();
    assert!(saved.groups.is_empty() && saved.others.is_empty());
    saved.use_launch_folder();
    assert!(saved.valid() && !saved.groups.is_empty());

    // Both the primary and additional windows of an older profile can be blank.
    let path = settings::config_file("workspace.json").unwrap();
    let mut second = first.clone();
    second.groups.get_mut(&0).unwrap().tabs[0].title = Some("Second".into());
    let mut old = blank.clone();
    old.others = vec![blank.clone(), first, blank.clone(), second, blank.clone()];
    std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    let desktop = windows::read_layout().unwrap();
    assert_eq!(desktop.groups[&0].tabs[0].path.as_ref(), Some(&root.path));
    assert_eq!(desktop.others.len(), 1);
    assert_eq!(
        desktop.others[0].groups[&0].tabs[0].title.as_deref(),
        Some("Second")
    );
    old.others = vec![blank];
    std::fs::write(path, serde_json::to_vec(&old).unwrap()).unwrap();
    let desktop = windows::read_layout().unwrap();
    assert!(desktop.groups.is_empty() && desktop.others.is_empty());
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
