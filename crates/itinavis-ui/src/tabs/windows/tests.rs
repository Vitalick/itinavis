use super::{Arc, LocalFiles, Location, Windows, Workspace};
use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};
use itinavis_files_ui::{FileDesign, FileLayout};

#[cfg(target_os = "macos")]
#[gpui_kit::test]
async fn mac_fullscreen_shortcut_toggles_the_window_and_preserves_the_menu(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, _) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            crate::bind_keys(cx);
            Workspace::workspace_window(folder, cx)
        })
        .await
        .unwrap();
    cx.run_until_parked();
    for fullscreen in [true, false] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press("ctrl-cmd-f", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.is_fullscreen(), fullscreen);
            assert!(win.try_find("view-menu").is_none());
            assert!(win.find("window-new").visible());
            assert!(
                cx.get_menus()
                    .unwrap()
                    .iter()
                    .any(|menu| menu.name.as_ref() == itinavis::label("menu.view"))
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn moving_to_a_new_window_and_back_preserves_the_pane_and_draft(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            crate::bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    let original = cx.update(|cx| w.read(cx).files[&0].pane.entity_id());
    // Keep a second tab so the source remains available for the return trip.
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.create_tab(0, None, win, cx);
            w.select_tab(0, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    for action in ["ctrl-f", "draft", "job-hide"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            match action {
                "draft" => win.input("*.log", cx),
                "job-hide" => win.click("job-hide", cx),
                _ => win.press(action, cx),
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.press("ctrl-down", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.input("unfinished", cx);
        w.update(cx, |w, cx| {
            w.update_pane(cx, |p, cx| {
                p.set_design(Some(FileDesign::Finder), cx);
                p.set_layout(FileLayout::SmallIcons, cx);
            });
            w.new_window(Some(0), win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let windows = cx.update(|cx| cx.global::<Windows>().0.clone());
    assert_eq!(windows.len(), 2);
    let target = windows[1].owner.upgrade().unwrap();
    // The folder and its searches are independent tabs. Only moving the
    // search itself transfers its form, results and task-list entry.
    let search = cx.update(|cx| {
        let current = w.read(cx);
        assert!(
            current
                .activities
                .has(itinavis_files_ui::ActivityKind::Search)
        );
        assert!(
            !target
                .read(cx)
                .activities
                .has(itinavis_files_ui::ActivityKind::Search)
        );
        *current
            .files
            .iter()
            .find(|(_, slot)| slot.pane.read(cx).is_search())
            .unwrap()
            .0
    });
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.transfer_to_window(search, &windows[1], None, win, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        use itinavis_files_ui::ActivityKind;
        assert!(!w.read(cx).activities.has(ActivityKind::Search));
        assert!(target.read(cx).activities.has(ActivityKind::Search));
    });
    for action in ["retype", "check", "transfer"] {
        cx.update_window(windows[1].handle, |_, win, cx| {
            win.render_frame(cx);
            match action {
                "retype" => {
                    let active = target.read(cx).active;
                    assert!(win.find(("tab", active)).visible());
                    assert_eq!(win.find("search_mask").value(), Some("*.log"));
                    win.press(crate::tests::SELECT_ALL_TEXT, cx);
                    win.input("*.rs", cx);
                }
                "check" => {
                    assert_eq!(win.find("search_mask").value(), Some("*.rs"));
                    win.click("job-hide", cx);
                }
                _ => target.update(cx, |w, cx| {
                    assert_eq!(w.files[&w.active].pane.entity_id(), original);
                    let search = *w
                        .files
                        .iter()
                        .find(|(_, slot)| slot.pane.read(cx).is_search())
                        .unwrap()
                        .0;
                    w.transfer_to_window(search, &windows[0], None, win, cx);
                }),
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(window, |_, win, cx| {
        use gpui_kit::component::ActiveTheme;
        win.render_frame(cx);
        assert_eq!(win.find("search_mask").value(), Some("*.rs"));
        let dark = cx.theme().is_dark();
        w.update(cx, |w, cx| w.perform(crate::menus::Item::Theme, win, cx));
        assert_ne!(dark, cx.theme().is_dark());
        assert!(target.read(cx).settings.appearance == w.read(cx).settings.appearance);
        target.update(cx, |other, cx| {
            let mut next = other.settings.clone();
            next.viewers.remember = !other.settings.viewers.remember;
            other.publish_settings(next, cx);
            other.save_settings(cx);
        });
        assert_eq!(
            target.read(cx).settings.viewers.remember,
            w.read(cx).settings.viewers.remember
        );
        assert!(crate::settings::Settings::read().appearance == w.read(cx).settings.appearance);
    })
    .unwrap();
    cx.update_window(windows[1].handle, |_, win, cx| {
        win.render_frame(cx);
        target.update(cx, |w, cx| {
            assert_eq!(w.files.len(), 1);
            assert_eq!(w.files[&w.active].pane.entity_id(), original);
            assert_eq!(w.active_pane(cx).design(), FileDesign::Finder);
            assert_eq!(w.active_pane(cx).layout(), FileLayout::SmallIcons);
            assert_eq!(
                win.find(w.command_input_id(w.active)).value(),
                Some("unfinished")
            );
            w.transfer_to_window(w.active, &windows[0], None, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update_window(windows[1].handle, |_, _, _| ()).is_err());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let current = w.read(cx);
        assert_eq!(current.files.len(), 3);
        assert_eq!(current.files[&current.active].pane.entity_id(), original);
        assert_eq!(current.active_pane(cx).design(), FileDesign::Finder);
        assert_eq!(current.active_pane(cx).layout(), FileLayout::SmallIcons);
        assert_eq!(
            win.find(current.command_input_id(current.active)).value(),
            Some("unfinished")
        );
        win.press("alt-3", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(w.read(cx).files.len(), 3);
        assert_eq!(
            w.read(cx).files[&w.read(cx).active].pane.entity_id(),
            original
        );
        assert!(target.read(cx).files.is_empty());
        assert!(
            w.read(cx)
                .activities
                .has(itinavis_files_ui::ActivityKind::Search)
        );
        assert!(
            !target
                .read(cx)
                .activities
                .has(itinavis_files_ui::ActivityKind::Search)
        );
    });
}

#[gpui_kit::test]
async fn panes_swap_at_the_center_and_move_to_an_empty_window(cx: &mut TestAppContext) {
    use super::{Landing, Target};
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let [a, b, empty] = cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
        crate::bind_keys(cx);
        [false, false, true].map(|empty| {
            let folder = folder.clone();
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::init_workspace(folder, true, empty, win, cx))
            })
        })
    });
    let (left, a) = a.await.unwrap();
    let (right, b) = b.await.unwrap();
    let (third, empty) = empty.await.unwrap();
    cx.run_until_parked();
    let other = cx.update(|cx| b.read(cx).files[&0].pane.entity_id());
    let original = cx
        .update_window(left, |_, win, cx| {
            let target = Target::for_handle(right, cx).unwrap();
            a.update(cx, |w, cx| {
                w.create_tab(0, None, win, cx);
                w.create_tab(1, None, win, cx);
                w.select_tab(1, win, cx);
                w.groups.get_mut(&0).unwrap().set_marks(&[0, 2], 2);
                let original = [0, 1, 2].map(|i| w.files[&i].pane.entity_id());
                // A stale landing or a miss outside a populated pane must be a no-op.
                for landing in [Some(Landing::append(99)), None] {
                    w.transfer_pane_to_window(0, &target, landing, win, cx);
                    assert_eq!(w.groups[&0].tabs, [0, 1, 2]);
                }
                w.transfer_pane_to_window(0, &target, Some(Landing::append(0)), win, cx);
                assert_eq!(w.groups.len(), 1);
                assert_eq!(w.files.len(), 1);
                assert_eq!(w.files[&w.active].pane.entity_id(), other);
                original
            })
        })
        .unwrap();
    cx.run_until_parked();
    let check = |w: &Workspace| {
        let pane = &w.groups[&w.group(w.active)];
        assert_eq!(
            pane.tabs
                .iter()
                .map(|t| w.files[t].pane.entity_id())
                .collect::<Vec<_>>(),
            original
        );
        assert_eq!(w.active, pane.tabs[1]);
        assert_eq!(pane.active, w.active);
        assert_eq!(pane.anchor, Some(pane.tabs[2]));
        assert_eq!(
            pane.marked,
            [pane.tabs[0], pane.tabs[2]].into_iter().collect()
        );
    };
    cx.update_window(right, |_, win, cx| {
        win.render_frame(cx);
        let target = Target::for_handle(third, cx).unwrap();
        b.update(cx, |w, cx| {
            check(w);
            w.transfer_pane_to_window(w.group(w.active), &target, None, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update_window(right, |_, _, _| ()).is_err());
    cx.update_window(third, |_, win, cx| {
        win.render_frame(cx);
        check(empty.read(cx));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn last_tab_transfer_promotes_receiver_but_manual_close_leaves_empty_window(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, source) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            crate::bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, false, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let original = cx.update(|cx| source.read(cx).files[&0].pane.entity_id());
    cx.update_window(window, |_, win, cx| {
        source.update(cx, |w, cx| w.new_window(Some(0), win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update_window(window, |_, _, _| ()).is_err());
    let windows = cx.update(|cx| cx.global::<Windows>().0.clone());
    assert_eq!(windows.len(), 1);
    let target = windows[0].owner.upgrade().unwrap();
    cx.update_window(windows[0].handle, |_, win, cx| {
        target.update(cx, |w, cx| {
            assert!(!w.secondary_window);
            assert!(w.closed_windows.is_empty());
            assert_eq!(w.files[&w.active].pane.entity_id(), original);
            w.close_tab(w.active, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(windows[0].handle, |_, win, cx| {
        win.render_frame(cx);
        assert!(target.read(cx).files.is_empty());
        assert!(win.find("empty-window").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn last_tab_transfer_keeps_unsaved_editor_reachable(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, source) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            crate::bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, false, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        source.update(cx, |w, cx| w.edit_document(true, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.input("unsaved", cx);
        source.update(cx, |w, cx| {
            assert_eq!(w.editor.as_ref().unwrap().read(cx).dirty_names(cx).len(), 1);
            w.new_window(Some(0), win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let w = source.read(cx);
        assert!(w.preview.as_ref().unwrap().editing);
        assert!(win.find("editor.save").visible());
        assert!(!w.files.contains_key(&0));
        assert_eq!(w.editor.as_ref().unwrap().read(cx).dirty_names(cx).len(), 1);
    })
    .unwrap();
}
