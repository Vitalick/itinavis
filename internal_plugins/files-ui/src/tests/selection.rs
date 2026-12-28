use super::*;
mod rectangle;
use crate::{PaneCommand, PaneEvent};
use gpui_kit::{
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
};
use std::time::Duration;

#[gpui_kit::test]
fn keyboard_range_retracts_preserves_prior_marks_and_skips_parent(cx: &mut TestAppContext) {
    let pane = cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx));
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        assert!(p.on_parent());
        p.extend_selection(1, cx);
        assert_eq!(p.marked.len(), 1);
        p.extend_selection(-1, cx);
        assert!(p.marked.is_empty());
        p.step(3, cx);
        p.mark(cx);
        p.step(isize::MIN, cx);
        p.extend_selection(isize::MAX, cx);
        assert_eq!(p.marked.len(), 4);
        assert_eq!(p.marked_size.bytes, 7);
        p.extend_selection(isize::MIN, cx);
        assert_eq!(p.marked.len(), 1);
        assert_eq!(p.marked_size.bytes, 1);
        assert!(p.marked.contains(Path::new("/root/a.log")));
        p.step(1, cx);
        p.mark_range(cx);
        assert_eq!(p.marked.len(), 3);
        p.step(2, cx);
        p.extend_selection(1, cx);
        assert_eq!(p.marked.len(), 4);
        p.mark_all(cx);
        p.extend_selection(-1, cx);
        assert_eq!(p.marked.len(), 2);
        assert_eq!(p.marked_size.bytes, 5);
        p.go_to("/root/alpha".into(), cx);
    });
    cx.run_until_parked();
    pane.update(cx, |p, cx| {
        p.step(1, cx);
        p.mark_range(cx);
        assert_eq!(p.marked.len(), 1);
        assert!(p.marked.contains(Path::new("/root/alpha/alpha")));
    });
}

#[gpui_kit::test]
async fn right_click_opens_item_or_background_actions_in_both_modes(cx: &mut TestAppContext) {
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), PaneOptions::default(), cx))
            })
        })
        .await
        .unwrap();
    let events = cx.new(|cx| {
        cx.subscribe(&pane, |events: &mut Vec<_>, _, event, _| {
            if let PaneEvent::Command(command) = event {
                events.push(*command);
            }
        })
        .detach();
        Vec::new()
    });
    cx.simulate_window_resize(window, size(px(620.), px(600.)));
    cx.run_until_parked();
    for (file, marks) in [(true, false), (false, false), (false, true)] {
        pane.update(cx, |p, cx| {
            p.options.right_button_marks = marks;
            cx.notify();
        });
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let position = if file {
                win.find(Arc::<Path>::from(Path::new("/root/a.log")))
                    .bounds()
                    .center()
            } else {
                let b = win.find("files-background").bounds();
                point(b.center().x, b.bottom() - px(12.))
            };
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    button: MouseButton::Right,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.press("down", cx);
            if file {
                win.press("down", cx);
                win.press("down", cx);
            }
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        events.update(cx, |events, _| {
            assert_eq!(
                events.pop(),
                Some(if file {
                    PaneCommand::View
                } else {
                    PaneCommand::Create
                })
            )
        });
    }
}

#[gpui_kit::test]
async fn keyboard_menu_reveals_the_file_cursor_after_scrolling_away(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    for i in 0..50 {
        std::fs::write(temp.path().join(format!("{i:02}.txt")), b"test").unwrap();
    }
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let options = PaneOptions {
        system_context_menu: false,
        ..Default::default()
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(folder, options, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(620.), px(480.)));
    cx.run_until_parked();
    let path = temp.path().join("00.txt");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(Arc::<Path>::from(path.as_path()), cx);
        win.render_frame(cx);
        pane.read(cx)
            .scroll
            .scroll_to_item(45, gpui_kit::ScrollStrategy::Top);
        win.render_frame(cx);
        assert!(pane.read(cx).context_menu_anchor().is_none());
        assert!(win.try_find(Arc::<Path>::from(path.as_path())).is_none());
        pane.update(cx, |p, cx| p.open_context(win, cx));
        win.simulate_next_frame(cx);
        win.render_frame(cx);
    })
    .unwrap();
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.simulate_next_frame(cx);
            win.render_frame(cx);
        })
        .unwrap();
    }
    cx.update_window(window, |_, win, cx| {
        assert_eq!(pane.read(cx).current().unwrap().path, path);
        assert!(pane.read(cx).context_menu_anchor().is_some());
        assert!(win.try_find("popup-menu").is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn parent_row_right_click_marks_measures_and_opens_the_current_folder_menu(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("Users");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("file"), b"hello").unwrap();
    std::fs::write(temp.path().join("outside"), b"outside").unwrap();
    let location = Location {
        source: Arc::new(LocalFiles),
        path: dir.clone(),
    };
    let options = PaneOptions {
        right_button_marks: true,
        system_context_menu: false,
        ..Default::default()
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(location, options, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(700.), px(640.)));
    cx.run_until_parked();
    pane.update(cx, |p, cx| p.step(1, cx));
    for marked in [true, false] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.right_click("parent-row", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let p = pane.read(cx);
            assert!(p.on_parent());
            assert_eq!(p.current_folder_marked(), marked);
            assert_eq!(p.has_selection(), marked);
            let size = win.find("current-folder-size").bounds();
            let column = p.set().fields.iter().position(|f| f.id == "size").unwrap();
            let header = win.find(("column", column)).bounds();
            assert!(size.left() >= header.left() && size.right() <= header.right());
            assert_eq!(p.current_folder_entry().size, Some(5));
            if marked {
                assert_eq!(p.selection_source().path, temp.path());
                assert_eq!(p.selected_items()[0].path, dir);
                assert_eq!(p.marked_size.bytes, 5);
                assert!(p.selection_conflicts_with(&dir.join("child")));
            }
        })
        .unwrap();
    }
    pane.update(cx, |p, cx| {
        p.options.right_button_marks = false;
        p.step(1, cx);
        p.mark(cx);
    });
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.right_click("parent-row", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let p = pane.read(cx);
        assert!(p.on_parent());
        assert!(p.marked.is_empty());
        assert_eq!(p.cursor_path(), Some(dir.as_path()));
        assert!(win.find("popup-menu").visible());
        assert!(win.find("shortcut-F8").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn right_click_measures_a_newly_marked_local_folder(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("Documents");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("file"), b"hello").unwrap();
    let location = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let options = PaneOptions {
        right_button_marks: true,
        ..Default::default()
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(location, options, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    for (mode, marked, size) in [
        (crate::FolderSpace::Mark, true, None),
        (crate::FolderSpace::MarkAndMeasure, false, None),
        (crate::FolderSpace::MarkAndMeasure, true, Some(5)),
    ] {
        cx.update_window(window, |_, win, cx| {
            pane.update(cx, |p, _| p.options.folder_space = mode);
            win.render_frame(cx);
            win.right_click(Arc::<Path>::from(dir.as_path()), cx);
        })
        .unwrap();
        cx.run_until_parked();
        pane.update(cx, |p, _| {
            assert_eq!(p.marked.contains(&dir), marked);
            assert_eq!(p.current().unwrap().size, size);
            assert_eq!(p.marked_size.bytes, u128::from(size.unwrap_or_default()));
        });
    }
}

#[gpui_kit::test]
async fn shift_click_ctrl_click_and_right_drag(cx: &mut TestAppContext) {
    let options = PaneOptions {
        right_button_marks: true,
        ..Default::default()
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), options, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(620.), px(480.)));
    cx.run_until_parked();
    let click = |cx: &mut TestAppContext, path: &str, shift: bool, control: bool| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let position = win
                .find(Arc::<Path>::from(Path::new(path)))
                .bounds()
                .center();
            let modifiers = Modifiers {
                shift,
                control,
                ..Default::default()
            };
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position,
                    modifiers,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    modifiers,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
    };
    click(cx, "/root/alpha", false, false);
    click(cx, "/root/a.log", true, false);
    pane.update(cx, |p, _| assert_eq!(p.marked.len(), 3));
    click(cx, "/root/beta", false, true);
    pane.update(cx, |p, _| assert_eq!(p.marked.len(), 2));
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.right_click(Arc::<Path>::from(Path::new("/root/beta")), cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane.update(cx, |p, _| {
        assert_eq!(p.marked.len(), 3);
        assert!(p.scan.is_none());
        p.options.auto_measure_remote = true;
    });
    for marked in [0, 3] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let start = win
                .find(Arc::<Path>::from(Path::new("/root/alpha")))
                .bounds()
                .center();
            let end = win
                .find(Arc::<Path>::from(Path::new("/root/a.log")))
                .bounds()
                .center();
            let button = MouseButton::Right;
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position: start,
                    button,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: end,
                    pressed_button: Some(button),
                    ..Default::default()
                }),
                cx,
            );
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position: end,
                    button,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            let p = pane.read(cx);
            for path in ["/root/alpha", "/root/beta"] {
                assert_eq!(p.measurement_pending(Path::new(path)), marked != 0);
            }
            assert!(!p.measurement_pending(Path::new("/root/a.log")));
        })
        .unwrap();
        cx.run_until_parked();
        pane.update(cx, |p, _| assert_eq!(p.marked.len(), marked));
    }
}

#[gpui_kit::test]
async fn right_hold_and_keyboard_use_same_menu_without_changing_marks(cx: &mut TestAppContext) {
    let options = PaneOptions {
        right_button_marks: true,
        ..Default::default()
    };
    let (window, pane) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |_, cx| {
                cx.new(|cx| FilePane::new(root(Arc::default()), options, cx))
            })
        })
        .await
        .unwrap();
    let events = cx.new(|cx| {
        cx.subscribe(&pane, |events: &mut Vec<_>, _, event, _| {
            if let PaneEvent::Command(command) = event {
                events.push(*command);
            }
        })
        .detach();
        Vec::new()
    });
    cx.simulate_window_resize(window, size(px(620.), px(480.)));
    cx.run_until_parked();
    for hold in [true, false] {
        let position = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let position = win
                    .find(Arc::<Path>::from(Path::new("/root/a.log")))
                    .bounds()
                    .center();
                if hold {
                    win.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            position,
                            button: MouseButton::Right,
                            click_count: 1,
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.render_frame(cx);
                } else {
                    pane.update(cx, |p, cx| p.open_context(win, cx));
                }
                position
            })
            .unwrap();
        cx.run_until_parked();
        cx.background_executor.advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if hold {
                win.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        button: MouseButton::Right,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
            }
            // Open, Rename, View
            win.press("down", cx);
            win.press("down", cx);
            win.press("down", cx);
            win.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        pane.update(cx, |p, _| assert!(p.marked.is_empty()));
        events.update(cx, |events, _| {
            assert_eq!(events.pop(), Some(PaneCommand::View))
        });
    }
}
