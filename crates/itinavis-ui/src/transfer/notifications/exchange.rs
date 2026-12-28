use super::{Status, wait_for, workspace};
use gpui_kit::{
    App, AppContext, ClipboardEntry, ClipboardItem, ExternalPaths, FileDropEvent, Pixels,
    PlatformInput, Point, TestAppContext, Window, component::WindowExt, test::TestWindowExt,
};
use itinavis::Axis;
use itinavis_files::{Entry, FileSource, LocalFiles, Location};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

fn folder(root: &Path, name: &str) -> Location {
    let path = root.join(name);
    fs::create_dir(&path).unwrap();
    Location {
        source: Arc::new(LocalFiles),
        path,
    }
}
fn external(
    win: &mut Window,
    cx: &mut App,
    position: Point<Pixels>,
    items: &[PathBuf],
    cancel: bool,
) {
    let paths = ExternalPaths(items.iter().cloned().collect());
    for event in [
        FileDropEvent::Entered { position, paths },
        FileDropEvent::Pending { position },
        if cancel {
            FileDropEvent::Exited
        } else {
            FileDropEvent::Submit { position }
        },
    ] {
        win.dispatch_event(PlatformInput::FileDrop(event), cx);
        win.render_frame(cx);
    }
}

#[gpui_kit::test]
async fn external_paths_confirm_real_files_and_directories_at_drop_target(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let source = folder(temp.path(), "from");
    let target = folder(temp.path(), "to");
    let sub = folder(&target.path, "nested");
    let hidden = folder(temp.path(), "inactive");
    let a = source.path.join("с пробелами.txt");
    let b = source.path.join("b.txt");
    fs::write(&a, b"alpha").unwrap();
    fs::write(&b, b"beta").unwrap();
    let dir = folder(&source.path, "папка");
    fs::write(dir.path.join("child"), b"tree").unwrap();
    let items = [a.clone(), b, dir.path.clone()];
    let (window, w) = workspace(cx, &target).await;
    let inactive = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                w.settings.show_tabs = true;
                w.settings.tab_bar.hide_single = false;
                w.create_tab(0, Some(hidden.clone()), win, cx);
                let inactive = w.active;
                w.select_tab(0, win, cx);
                inactive
            })
        })
        .unwrap();
    cx.run_until_parked();
    for (i, dest) in [&target, &hidden, &sub, &target, &sub, &hidden]
        .into_iter()
        .enumerate()
    {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let end = match i {
                1 | 5 => win.find(("tab", inactive)).bounds().center(),
                2 | 4 => win
                    .find(Arc::<Path>::from(sub.path.clone()))
                    .bounds()
                    .center(),
                _ => win.find(("body", 0usize)).bounds().center(),
            };
            external(win, cx, end, &items, i == 0);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(w.read(cx).transfers.jobs.len(), i.saturating_sub(3));
            if i == 0 {
                assert!(!win.has_active_dialog(cx));
                return;
            }
            assert!(
                win.has_active_dialog(cx),
                "no confirmation at step {i}, notice {:?}, drag {}",
                w.read(cx).notice,
                cx.has_active_drag()
            );
            assert_eq!(win.find("tx-path").value(), dest.path.to_str());
            assert!(win.try_find(("tx-entry", 2usize)).is_some());
            win.press(if i >= 3 { "enter" } else { "escape" }, cx);
        })
        .unwrap();
        cx.run_until_parked();
        if i >= 3 {
            wait_for(cx, &w, |w| {
                w.transfers.jobs.len() == i - 2
                    && w.transfers
                        .jobs
                        .iter()
                        .all(|job| matches!(job.state, Status::Done))
            });
        }
        for name in ["с пробелами.txt", "b.txt", "папка/child"] {
            if i >= 3 {
                assert_eq!(
                    fs::read(dest.path.join(name)).unwrap(),
                    fs::read(source.path.join(name)).unwrap()
                );
            } else {
                assert!(!dest.path.join(name).exists());
            }
        }
    }
}

#[gpui_kit::test]
async fn file_drag_into_directory_in_same_list_and_both_pane_axes(cx: &mut TestAppContext) {
    for axis in [Axis::Columns, Axis::Rows] {
        let temp = tempfile::tempdir().unwrap();
        let source = folder(temp.path(), "from");
        let target = folder(temp.path(), "to");
        let sub = folder(&source.path, "sub");
        let inside = folder(&sub.path, "descendant");
        let nested = folder(&target.path, "nested");
        let a = source.path.join("a");
        fs::write(&a, b"copy").unwrap();
        let (window, w) = workspace(cx, &source).await;
        let peer = cx
            .update_window(window, |_, win, cx| {
                w.update(cx, |w, cx| {
                    let peer = w.split_leaf(0, axis);
                    w.add_files(peer, target.clone(), win, cx);
                    w.select_tab(0, win, cx);
                    w.files[&0]
                        .pane
                        .update(cx, |p, cx| p.set_brief(axis == Axis::Rows, cx));
                    peer
                })
            })
            .unwrap();
        cx.run_until_parked();
        for (i, dest) in [&sub, &nested].into_iter().enumerate() {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let start = win.find(Arc::<Path>::from(a.clone())).bounds().center();
                let end = win
                    .find(Arc::<Path>::from(dest.path.clone()))
                    .bounds()
                    .center();
                win.drag(start, end, cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(win.find("tx-path").value(), dest.path.to_str());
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
            assert_eq!(fs::read(dest.path.join("a")).unwrap(), b"copy");
            assert!(a.is_file());
        }
        cx.update(|cx| {
            let pane = w.read(cx).files[&peer].pane.clone();
            pane.update(cx, |p, cx| p.go_to(sub.path.clone(), cx));
        });
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let start = win
                .find(Arc::<Path>::from(sub.path.clone()))
                .bounds()
                .center();
            let end = win
                .find(Arc::<Path>::from(inside.path.clone()))
                .bounds()
                .center();
            win.drag(start, end, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx));
            assert_eq!(w.read(cx).transfers.jobs.len(), 2);
            assert!(fs::read_dir(&inside.path).unwrap().next().is_none());
        })
        .unwrap();
    }
}

struct Remote;
impl FileSource for Remote {
    fn is_remote(&self) -> bool {
        true
    }
    fn list(&self, path: &Path) -> io::Result<Vec<Entry>> {
        LocalFiles.list(path)
    }
    fn open(&self, path: &Path) -> io::Result<Box<dyn io::Read + Send>> {
        LocalFiles.open(path)
    }
    fn is_link(&self, path: &Path) -> io::Result<bool> {
        LocalFiles.is_link(path)
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[gpui_kit::test]
async fn file_drag_return_distinguishes_external_files_from_the_source_tab(
    cx: &mut TestAppContext,
) {
    use super::OutgoingFiles;
    use gpui_kit::{point, px};
    let temp = tempfile::tempdir().unwrap();
    let source = folder(temp.path(), "source");
    let child = folder(&source.path, "child");
    let target = folder(temp.path(), "target");
    let file = source.path.join("a.txt");
    fs::write(&file, "file").unwrap();
    let (window, w) = workspace(cx, &source).await;
    let tab = cx
        .update_window(window, |_, win, cx| {
            cx.set_global(OutgoingFiles::default());
            w.update(cx, |w, cx| {
                w.settings.show_tabs = true;
                w.settings.tab_bar.hide_single = false;
                w.create_tab(0, Some(target.clone()), win, cx);
                let tab = w.active;
                w.select_tab(0, win, cx);
                tab
            })
        })
        .unwrap();
    cx.run_until_parked();
    // Finder or Explorer offers the very same path. The destination alone must not reject it.
    for (i, expected) in [Some(&source), None, Some(&target), Some(&child), None, None]
        .into_iter()
        .enumerate()
    {
        let picked = if i == 4 { &child.path } else { &file };
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let start = win
                .find(Arc::<Path>::from(picked.as_path()))
                .bounds()
                .center();
            if i != 0 {
                use gpui_kit::{MouseButton, MouseDownEvent, MouseMoveEvent};
                win.simulate_mouse_move(start, cx);
                win.render_frame(cx);
                win.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        position: start,
                        button: MouseButton::Left,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                // Still in the source pane. The OS must already own the
                // gesture before the pointer ever reaches the window edge.
                win.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: start + point(px(16.), px(0.)),
                        pressed_button: Some(MouseButton::Left),
                        ..Default::default()
                    }),
                    cx,
                );
            }
        })
        .unwrap();
        cx.run_until_parked();
        let end = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(cx.global::<OutgoingFiles>().0.len(), i);
                assert!(!cx.has_active_drag(), "GPUI caption still active");
                match i {
                    2 => win.find(("tab", tab)).bounds().center(),
                    3 | 4 => win
                        .find(Arc::<Path>::from(child.path.as_path()))
                        .bounds()
                        .center(),
                    5 => win.find(("tab", 0usize)).bounds().center(),
                    _ => win.find(("body", 0usize)).bounds().center(),
                }
            })
            .unwrap();
        #[cfg(target_os = "macos")]
        cx.update_window(window, |_, win, cx| {
            external(win, cx, end, std::slice::from_ref(picked), false);
        })
        .unwrap();
        #[cfg(windows)]
        {
            use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE};
            let (context, pt) = cx
                .update_window(window, |_, win, cx| {
                    let pt = windows::Win32::Foundation::POINTL {
                        x: (f32::from(end.x) * win.scale_factor()) as i32,
                        y: (f32::from(end.y) * win.scale_factor()) as i32,
                    };
                    (win.to_async(cx), pt)
                })
                .unwrap();
            crate::Workspace::test_shell_drop(
                context,
                w.downgrade(),
                pt,
                picked,
                match (expected, i) {
                    (None, _) => DROPEFFECT_NONE,
                    (Some(_), 0) => DROPEFFECT_COPY,
                    (Some(_), _) => DROPEFFECT_MOVE,
                },
                i != 0,
                Default::default(),
            );
        }
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.has_active_dialog(cx), expected.is_some(), "step {i}");
            if let Some(dest) = expected {
                assert_eq!(win.find("tx-path").value(), dest.path.to_str());
                win.press("escape", cx);
            }
            assert!(w.read(cx).transfers.jobs.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
    }

    #[cfg(windows)]
    {
        // The last simulated outgoing gesture is still active in the first
        // window. Crossing a second window must preserve Explorer's caption.
        let (other, receiver) = cx
            .update(|cx| crate::Workspace::workspace_window(target.clone(), cx))
            .await
            .unwrap();
        cx.run_until_parked();
        let context = cx
            .update_window(other, |_, win, cx| win.to_async(cx))
            .unwrap();
        crate::Workspace::test_shell_drop(
            context,
            receiver.downgrade(),
            windows::Win32::Foundation::POINTL { x: -10, y: -10 },
            &file,
            windows::Win32::System::Ole::DROPEFFECT_NONE,
            true,
            Default::default(),
        );
        let (context, pt) = cx
            .update_window(other, |_, win, cx| {
                win.render_frame(cx);
                let center = win.find(("body", 0usize)).bounds().center();
                let pt = windows::Win32::Foundation::POINTL {
                    x: (f32::from(center.x) * win.scale_factor()) as i32,
                    y: (f32::from(center.y) * win.scale_factor()) as i32,
                };
                (win.to_async(cx), pt)
            })
            .unwrap();
        crate::Workspace::test_shell_drop(
            context,
            receiver.downgrade(),
            pt,
            &file,
            windows::Win32::System::Ole::DROPEFFECT_MOVE,
            true,
            windows::Win32::System::SystemServices::MK_SHIFT,
        );
        cx.run_until_parked();
        assert!(file.is_file());
        cx.update_window(other, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("tx-path").value(), target.path.to_str());
            win.click("ok", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(other, |_, win, cx| {
            win.render_frame(cx);
            assert!(!win.has_active_dialog(cx), "move review still open");
        })
        .unwrap();
        wait_for(cx, &receiver, |w| {
            w.transfers.jobs.len() == 1 && matches!(w.transfers.jobs[0].state, Status::Done)
        });
        assert_eq!(fs::read(target.path.join("a.txt")).unwrap(), b"file");
        assert!(!file.exists());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(w.read(cx).active_pane(cx).ready());
            assert!(win.try_find(Arc::<Path>::from(file)).is_none());
        })
        .unwrap();
    }
}

#[cfg(windows)]
#[gpui_kit::test]
async fn file_drag_explorer_uses_release_keys_and_waits_for_confirmation(cx: &mut TestAppContext) {
    use windows::Win32::{
        Foundation::POINTL,
        System::{
            Ole::{DROPEFFECT_MOVE, MK_ALT},
            SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS},
        },
    };
    let temp = tempfile::tempdir().unwrap();
    let source = folder(temp.path(), "from");
    let target = folder(temp.path(), "target");
    let nested = folder(&target.path, "folder");
    let hidden = folder(temp.path(), "tab");
    let file = source.path.join("Пример.txt");
    fs::write(&file, "payload").unwrap();
    let (window, w) = workspace(cx, &target).await;
    let tab = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                w.settings.show_tabs = true;
                w.create_tab(0, Some(hidden.clone()), win, cx);
                let tab = w.active;
                w.select_tab(0, win, cx);
                tab
            })
        })
        .unwrap();
    cx.run_until_parked();
    for (keys, dest, confirm) in [
        (MODIFIERKEYS_FLAGS(0), &hidden, false),
        (MK_CONTROL, &target, true),
        (MODIFIERKEYS_FLAGS(MK_ALT), &nested, false),
        (MK_CONTROL | MK_SHIFT, &nested, true),
        (MK_SHIFT, &hidden, true),
    ] {
        let (context, point, jobs) = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let center = if dest.path == hidden.path {
                    win.find(("tab", tab)).bounds().center()
                } else if dest.path == nested.path {
                    win.find(Arc::<Path>::from(nested.path.clone()))
                        .bounds()
                        .center()
                } else {
                    win.find(("body", 0usize)).bounds().center()
                };
                let pt = POINTL {
                    x: (f32::from(center.x) * win.scale_factor()) as i32,
                    y: (f32::from(center.y) * win.scale_factor()) as i32,
                };
                (win.to_async(cx), pt, w.read(cx).transfers.jobs.len())
            })
            .unwrap();
        crate::Workspace::test_shell_drop(
            context,
            w.downgrade(),
            point,
            &file,
            DROPEFFECT_MOVE,
            false,
            keys,
        );
        cx.run_until_parked();
        let link =
            keys.contains(MK_CONTROL | MK_SHIFT) || keys.contains(MODIFIERKEYS_FLAGS(MK_ALT));
        let output = dest.path.join(if link {
            "Пример.txt.lnk"
        } else {
            "Пример.txt"
        });
        assert!(!output.exists());
        assert_eq!(fs::read(&file).unwrap(), b"payload");
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.has_active_dialog(cx));
            if !link {
                assert_eq!(win.find("tx-path").value(), dest.path.to_str());
            }
            assert_eq!(w.read(cx).transfers.jobs.len(), jobs);
            if confirm {
                win.click("ok", cx);
            } else {
                win.press("escape", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        if confirm && !link {
            wait_for(cx, &w, |w| {
                w.transfers.jobs.len() == jobs + 1
                    && matches!(w.transfers.jobs[jobs].state, Status::Done)
            });
            assert_eq!(fs::read(&output).unwrap(), b"payload");
        }
        assert_eq!(
            output.is_file(),
            confirm,
            "{keys:?} {output:?} {:?}",
            cx.update(|cx| w.read(cx).notice.clone())
        );
        assert_eq!(file.is_file(), keys != MK_SHIFT);
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[gpui_kit::test]
async fn file_drag_outside_offers_only_local_paths_once(cx: &mut TestAppContext) {
    use super::OutgoingFiles;
    use gpui_kit::{MouseButton, MouseDownEvent, MouseMoveEvent, point, px};

    let temp = tempfile::tempdir().unwrap();
    let source = folder(temp.path(), "source");
    let dir = folder(&source.path, "папка").path;
    let marked = source.path.join("с пробелами.txt");
    let other = source.path.join("other.txt");
    fs::write(&marked, "alpha").unwrap();
    fs::write(&other, "beta").unwrap();
    let (window, w) = workspace(cx, &source).await;
    cx.update(|cx| cx.set_global(OutgoingFiles::default()));
    for path in [&dir, &marked] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(Arc::<Path>::from(path.as_path()), cx);
            win.press("space", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    let drag = |cx: &mut TestAppContext, window, path: &Path, cancel: bool, direct: bool| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let start = win.find(Arc::<Path>::from(path)).bounds().center();
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position: start,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            let motion = |x| {
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(x, start.y),
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                })
            };
            if direct {
                win.dispatch_event(motion(px(-10.)), cx);
                return;
            }
            let count = cx.global::<OutgoingFiles>().0.len();
            win.dispatch_event(motion(start.x + px(16.)), cx);
            assert!(cx.has_active_drag());
            assert_eq!(cx.global::<OutgoingFiles>().0.len(), count);
            if cancel {
                win.press("escape", cx);
                assert!(!cx.has_active_drag());
            }
            win.dispatch_event(motion(px(-10.)), cx);
            win.dispatch_event(motion(px(-20.)), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            if cx.has_active_drag() {
                win.press("escape", cx);
            }
            assert!(!win.has_active_dialog(cx));
        })
        .unwrap();
        cx.run_until_parked();
    };
    drag(cx, window, &marked, true, false);
    drag(cx, window, &other, false, false);
    drag(cx, window, &marked, false, false);
    drag(cx, window, &other, false, true);
    let remote = Location {
        source: Arc::new(Remote),
        path: source.path.clone(),
    };
    let (remote_window, _) = workspace(cx, &remote).await;
    drag(cx, remote_window, &other, false, false);
    cx.update(|cx| {
        let offered = &cx.global::<OutgoingFiles>().0;
        assert_eq!(offered.len(), 3);
        assert_eq!(offered[0], offered[2]);
        assert_eq!(offered[0].entries(), [(other, false)]);
        assert_eq!(offered[1].entries(), [(dir, true), (marked, false)]);
        assert!(w.read(cx).transfers.jobs.is_empty());
    });
}

#[gpui_kit::test]
async fn explorer_toolbar_copies_files_even_with_command_line_focus(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    use itinavis_files_ui::FileDesign;

    let temp = tempfile::tempdir().unwrap();
    let from = folder(temp.path(), "from");
    let to = folder(temp.path(), "to");
    let file = from.path.join("readme.txt");
    fs::write(&file, b"example").unwrap();
    let (window, w) = workspace(cx, &from).await;
    cx.simulate_window_resize(window, size(px(1100.), px(750.)));
    let pane = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            let pane = w.read(cx).files[&0].pane.clone();
            pane.update(cx, |p, cx| p.set_design(Some(FileDesign::Explorer), cx));
            pane
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click(Arc::<Path>::from(file), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let toolbar = |cx: &mut TestAppContext, action: &'static str| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(("local-command", 0usize), cx);
            win.render_frame(cx);
            win.click(action, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    toolbar(cx, "browser-copy");
    cx.update(|cx| pane.update(cx, |p, cx| p.go_to(to.path.clone(), cx)));
    cx.run_until_parked();
    toolbar(cx, "browser-paste");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert_eq!(win.find("tx-name").value(), Some("readme.txt"));
        assert_eq!(win.find("tx-path").value(), to.path.to_str());
        assert!(w.read(cx).transfers.jobs.is_empty());
        win.press("enter", cx);
    })
    .unwrap();
    wait_for(cx, &w, |w| {
        w.transfers.jobs.len() == 1 && matches!(w.transfers.jobs[0].state, Status::Done)
    });
    assert_eq!(fs::read(to.path.join("readme.txt")).unwrap(), b"example");
}

#[gpui_kit::test]
#[cfg(any(windows, target_os = "macos"))]
async fn context_copy_uses_all_marked_local_paths(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let from = folder(temp.path(), "from");
    let paths = ["a.txt", "б с пробелами.txt"].map(|name| from.path.join(name));
    for path in &paths {
        fs::write(path, b"example").unwrap();
    }
    let unmarked = from.path.join("other.txt");
    fs::write(&unmarked, b"other").unwrap();
    let (window, w) = workspace(cx, &from).await;
    gpui_kit::VisualTestContext::from_window(window, cx).simulate_accessibility_activation();
    cx.update(|cx| {
        w.update(cx, |w, cx| {
            w.update_pane(cx, |p, cx| {
                p.set_options(
                    itinavis_files_ui::PaneOptions {
                        system_context_menu: false,
                        ..Default::default()
                    },
                    cx,
                );
            });
        });
    });
    for path in &paths {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(Arc::<Path>::from(path.as_path()), cx);
            win.press("space", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    let current = Arc::<Path>::from(paths[0].as_path());
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.is_a11y_active());
        win.click(current.clone(), cx);
        win.render_frame(cx);
        win.right_click(current, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("popup-menu").is_some());
        win.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for key in ["menu", "shift-f10"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.try_find("popup-menu").is_none());
            assert!(w.read(cx).focus.is_focused(win), "before {key}");
            win.hover(Arc::<Path>::from(unmarked.as_path()), cx);
            win.press(key, cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let pane = w.read(cx).active_pane(cx);
            assert_eq!(pane.current().unwrap().path, paths[0]);
            assert_eq!(pane.selected_items().len(), paths.len());
            assert!(win.try_find("popup-menu").is_some(), "{key}");
            win.within("popup-menu").click("shortcut-Ctrl+C", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let clip = cx.read_from_clipboard().unwrap();
            let [ClipboardEntry::ExternalPaths(files)] = clip.entries() else {
                panic!("expected native files");
            };
            assert_eq!(files.paths().len(), paths.len());
            assert!(paths.iter().all(|p| files.paths().contains(p)));
        });
    }
}

#[gpui_kit::test]
async fn clipboard_local_and_remote_respects_focus_cancel_and_replacement(cx: &mut TestAppContext) {
    let copy = if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    };
    let paste = if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    };
    for remote in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let mut source = folder(temp.path(), "from");
        if remote {
            source.source = Arc::new(Remote);
        }
        let target = folder(temp.path(), "to");
        for name in ["a", "b", "c"] {
            fs::write(source.path.join(name), name).unwrap();
        }
        let (window, w) = workspace(cx, &source).await;
        let dest = cx
            .update_window(window, |_, win, cx| {
                win.activate_window();
                w.update(cx, |w, cx| {
                    let peer = w.split_leaf(0, Axis::Columns);
                    w.add_files(peer, target.clone(), win, cx);
                    w.select_tab(0, win, cx);
                    peer
                })
            })
            .unwrap();
        cx.run_until_parked();
        for name in ["a", "b"] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.click(Arc::<Path>::from(source.path.join(name)), cx);
                win.press("space", cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        let clip = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                win.press(copy, cx);
                let clip = cx.read_from_clipboard().unwrap();
                if remote {
                    assert!(clip.metadata().is_some());
                } else {
                    let [ClipboardEntry::ExternalPaths(paths)] = clip.entries() else {
                        panic!("expected native file paths")
                    };
                    assert_eq!(paths.paths().len(), 2);
                }
                w.update(cx, |w, cx| w.select_tab(dest, win, cx));
                clip
            })
            .unwrap();
        cx.run_until_parked();
        let text = ClipboardItem::new_string(source.path.display().to_string());
        // After restoring the file list, retry Paste without copying again.
        for (replacement, decision) in [
            (None, Some("escape")),
            (Some(text), None),
            (Some(clip), Some("escape")),
            (None, Some("enter")),
        ] {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                if let Some(item) = replacement {
                    cx.write_to_clipboard(item);
                }
                win.press(paste, cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(w.read(cx).transfers.jobs.is_empty());
                let Some(key) = decision else {
                    assert!(!win.has_active_dialog(cx));
                    return;
                };
                assert_eq!(win.find("tx-path").value(), target.path.to_str());
                win.press(key, cx);
            })
            .unwrap();
            cx.run_until_parked();
            if decision == Some("escape") {
                cx.update_window(window, |_, win, cx| {
                    assert!(!win.has_active_dialog(cx));
                    assert!(w.read(cx).transfers.jobs.is_empty());
                })
                .unwrap();
                assert!(fs::read_dir(&target.path).unwrap().next().is_none());
            }
        }
        wait_for(cx, &w, |w| {
            w.transfers.jobs.len() == 1 && matches!(w.transfers.jobs[0].state, Status::Done)
        });
        for name in ["a", "b"] {
            assert_eq!(
                fs::read(target.path.join(name)).unwrap(),
                fs::read(source.path.join(name)).unwrap()
            );
        }
        assert!(!target.path.join("c").exists());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(("local-command", dest), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            cx.write_to_clipboard(ClipboardItem::new_string("draft".into()));
            win.press(paste, cx);
            win.render_frame(cx);
            assert_eq!(
                win.find(w.read(cx).command_input_id(dest)).value(),
                Some("draft")
            );
            assert!(!win.has_active_dialog(cx));
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn clipboard_single_item_survives_navigation_but_not_disconnection(cx: &mut TestAppContext) {
    use std::sync::atomic::{AtomicBool, Ordering};
    let copy = if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    };
    let paste = if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    };
    for remote in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let mut source = folder(temp.path(), "from");
        if remote {
            source.source = Arc::new(Remote);
        }
        let dir = folder(&source.path, "to");
        let file = source.path.join("single");
        fs::write(&file, b"alpha").unwrap();
        let closed = Arc::new(AtomicBool::new(false));
        let (window, w) = workspace(cx, &source).await;
        cx.update_window(window, |_, win, cx| {
            if remote {
                w.update(cx, |w, _| {
                    w.files.get_mut(&0).unwrap().session =
                        Some(crate::remote::Live::for_test_connection(
                            "files",
                            source.clone(),
                            closed.clone(),
                        ))
                });
            }
            win.render_frame(cx);
            win.click(Arc::<Path>::from(file.clone()), cx);
            win.press(copy, cx);
            w.read(cx).files[&0]
                .pane
                .clone()
                .update(cx, |p, cx| p.go_to(dir.path.clone(), cx));
        })
        .unwrap();
        cx.run_until_parked();
        for disconnected in [false, true] {
            if !remote && disconnected {
                break;
            }
            if disconnected {
                // Keep the receiver valid so only the stale source can block Paste.
                let local = folder(temp.path(), "live-destination");
                cx.update_window(window, |_, win, cx| {
                    w.update(cx, |w, cx| w.create_tab(0, Some(local), win, cx));
                })
                .unwrap();
                cx.run_until_parked();
            }
            closed.store(disconnected, Ordering::Relaxed);
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let workspace = w.read(cx);
                assert!(workspace.file_target(workspace.active, cx).is_some());
                assert!(workspace.focus.is_focused(win));
                win.press(paste, cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert_eq!(win.has_active_dialog(cx), !disconnected);
                if disconnected {
                    return;
                }
                assert_eq!(win.find("tx-name").value(), Some("single"));
                let expected = if remote {
                    dir.path.to_string_lossy().replace('\\', "/")
                } else {
                    dir.path.display().to_string()
                };
                assert_eq!(win.find("tx-path").value(), Some(expected.as_str()));
                if remote {
                    let selection = cx.read_from_clipboard().unwrap();
                    win.click("tx-name", cx);
                    win.press("secondary-a", cx);
                    cx.write_to_clipboard(ClipboardItem::new_string("renamed.txt".into()));
                    win.press(paste, cx);
                    win.render_frame(cx);
                    assert_eq!(win.find("tx-name").value(), Some("renamed.txt"));
                    cx.write_to_clipboard(selection);
                }
                win.press(if remote { "escape" } else { "enter" }, cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        if remote {
            assert!(cx.update(|cx| w.read(cx).transfers.jobs.is_empty()));
        } else {
            wait_for(cx, &w, |w| {
                w.transfers.jobs.len() == 1 && matches!(w.transfers.jobs[0].state, Status::Done)
            });
            assert_eq!(fs::read(dir.path.join("single")).unwrap(), b"alpha");
        }
        assert_eq!(fs::read(file).unwrap(), b"alpha");
    }
}

#[gpui_kit::test]
async fn clipboard_groups_paths_from_multiple_directories(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let from = folder(temp.path(), "from");
    let other = folder(temp.path(), "other");
    let dest = folder(temp.path(), "dest");
    let a = from.path.join("a");
    let b = other.path.join("b");
    fs::write(&a, b"alpha").unwrap();
    fs::write(&b, b"beta").unwrap();
    let (window, w) = workspace(cx, &dest).await;
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let files = ExternalPaths([a.clone(), b, a].into_iter().collect());
        cx.write_to_clipboard(ClipboardItem::from(ClipboardEntry::ExternalPaths(files)));
        win.press(
            if cfg!(target_os = "macos") {
                "cmd-v"
            } else {
                "ctrl-v"
            },
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    for i in 1..=2 {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.has_active_dialog(cx), "missing review {i}");
            win.press("enter", cx);
        })
        .unwrap();
        wait_for(cx, &w, |w| {
            w.transfers.jobs.len() == i
                && w.transfers
                    .jobs
                    .iter()
                    .all(|job| matches!(job.state, Status::Done))
        });
    }
    assert_eq!(fs::read(dest.path.join("a")).unwrap(), b"alpha");
    assert_eq!(fs::read(dest.path.join("b")).unwrap(), b"beta");
}
