use super::workspace;
use crate::{Workspace, remote::Live, tabs::Resume};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Entity, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, TestAppContext, Window, component::WindowExt,
    point, px, size, test::TestWindowExt,
};
use itinavis::Axis;
use itinavis_files::{Entry, FileSource, LocalFiles, Location, Publication};
use std::{fs, io, path::Path, sync::Arc};

struct Pair {
    temp: tempfile::TempDir,
    window: AnyWindowHandle,
    workspace: Entity<Workspace>,
    peer: usize,
    alternate: usize,
}

impl Pair {
    async fn open(cx: &mut TestAppContext) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let folder = |name| {
            let path = temp.path().join(name);
            fs::create_dir(&path).unwrap();
            Location {
                source: Arc::new(LocalFiles),
                path,
            }
        };
        let source = folder("source");
        let dest = folder("target");
        let next = folder("alternate");
        fs::write(source.path.join("a.txt"), b"a").unwrap();
        fs::write(source.path.join("b.txt"), b"b").unwrap();
        let (window, workspace) = workspace(cx, &source).await;
        cx.simulate_window_resize(window, size(px(1200.), px(800.)));
        let (peer, alternate) = cx
            .update_window(window, |_, win, cx| {
                workspace.update(cx, |w, cx| {
                    w.settings.show_tabs = true;
                    w.settings.tab_bar.hide_single = false;
                    let peer = w.split_leaf(0, Axis::Columns);
                    w.add_files(peer, dest, win, cx);
                    w.create_tab(peer, Some(next), win, cx);
                    let alternate = w.active;
                    w.select_tab(peer, win, cx);
                    w.select_tab(0, win, cx);
                    (peer, alternate)
                })
            })
            .unwrap();
        cx.run_until_parked();
        Self {
            temp,
            window,
            workspace,
            peer,
            alternate,
        }
    }

    fn frame<R>(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let result = cx
            .update_window(self.window, |_, win, cx| {
                win.render_frame(cx);
                f(win, cx)
            })
            .unwrap();
        cx.run_until_parked();
        result
    }

    fn start(&self, cx: &mut TestAppContext, target: (&'static str, usize)) -> Point<Pixels> {
        let end = self.frame(cx, |win, _| win.find(target).bounds().center());
        self.start_at(cx, end);
        end
    }

    fn start_at(&self, cx: &mut TestAppContext, end: Point<Pixels>) {
        self.frame(cx, |win, cx| {
            let file = Arc::<Path>::from(self.temp.path().join("source/a.txt"));
            let start = win.find(file).bounds().center();
            win.simulate_mouse_move(start, cx);
            win.render_frame(cx);
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: start,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.render_frame(cx);
            for position in [start + point(px(12.), px(0.)), end] {
                win.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: Some(MouseButton::Left),
                        ..Default::default()
                    }),
                    cx,
                );
                win.render_frame(cx);
            }
            assert!(cx.has_active_drag());
            assert!(!win.has_active_dialog(cx));
        })
    }

    fn release(&self, cx: &mut TestAppContext, position: Point<Pixels>) {
        self.frame(cx, |win, cx| {
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        });
    }

    fn rejected(&self, cx: &mut TestAppContext, reason: &str) {
        self.frame(cx, |win, cx| {
            assert!(!cx.has_active_drag(), "{reason}: drag still active");
            assert!(
                !win.has_active_dialog(cx),
                "{reason}: unexpected transfer dialog"
            );
            assert!(
                self.workspace.read(cx).transfers.jobs.is_empty(),
                "{reason}: unexpected job"
            );
        });
        for dir in ["target", "alternate"] {
            assert_eq!(
                fs::read_dir(self.temp.path().join(dir)).unwrap().count(),
                0,
                "{reason}"
            );
        }
    }
}

struct ReadOnly;
impl FileSource for ReadOnly {
    fn publication(&self) -> Publication {
        Publication::ReadOnly
    }
    fn list(&self, _: &Path) -> io::Result<Vec<Entry>> {
        Ok(Vec::new())
    }
    fn open(&self, _: &Path) -> io::Result<Box<dyn io::Read + Send>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[gpui_kit::test]
async fn file_drag_uses_the_last_modifier_without_pointer_motion(cx: &mut TestAppContext) {
    use super::{Status, wait_for};
    use gpui_kit::{Modifiers, test::TestEventExt};
    let pair = Pair::open(cx).await;
    let source = pair.temp.path().join("source/a.txt");
    for (target, copy, folder) in [
        (("body", pair.peer), true, "target"),
        (("tab", pair.alternate), false, "alternate"),
    ] {
        let end = pair.start(cx, target);
        pair.frame(cx, |win, cx| {
            let select = |copy| {
                if cx.platform_info().is_mac() {
                    Modifiers {
                        alt: copy,
                        platform: !copy,
                        ..Default::default()
                    }
                } else {
                    Modifiers {
                        control: copy,
                        shift: !copy,
                        ..Default::default()
                    }
                }
            };
            let (before, release) = (select(!copy), select(copy));
            win.change_modifiers(before, cx);
            win.change_modifiers(release, cx);
            assert!(cx.has_active_drag());
            win.pointer_up(end, MouseButton::Left, cx);
            win.change_modifiers(Modifiers::default(), cx);
        });
        assert!(source.is_file());
        let dest = pair.temp.path().join(folder);
        pair.frame(cx, |win, cx| {
            assert_eq!(win.find("tx-path").value(), dest.to_str());
            win.click("ok", cx);
        });
        wait_for(cx, &pair.workspace, |w| {
            w.transfers.jobs.len() == if copy { 1 } else { 2 }
                && w.transfers
                    .jobs
                    .iter()
                    .all(|job| matches!(job.state, Status::Done))
        });
        assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"a");
        assert_eq!(source.is_file(), copy);
    }
}

#[gpui_kit::test]
async fn file_drag_rejects_parent_self_escape_and_release_outside(cx: &mut TestAppContext) {
    let pair = Pair::open(cx).await;
    let target = ("body", pair.peer);
    pair.frame(cx, |win, cx| {
        let source = win.find(("body", 0usize)).bounds();
        let parent = win
            .find_all("parent-row")
            .into_iter()
            .find(|e| source.contains(&e.bounds().center()))
            .unwrap();
        win.drag(
            parent.bounds().center(),
            win.find(target).bounds().center(),
            cx,
        );
    });
    pair.rejected(cx, "parent row");
    let end = pair.start(cx, ("tab", 0));
    pair.release(cx, end);
    pair.rejected(cx, "source tab");
    let end = pair.start(cx, target);
    pair.frame(cx, |win, cx| win.press("escape", cx));
    pair.release(cx, end);
    pair.rejected(cx, "Escape");
    pair.start(cx, target);
    pair.release(cx, point(px(1.), px(1.)));
    pair.rejected(cx, "outside both panes");
    let end = pair.start(cx, target);
    pair.frame(cx, |_, cx| {
        let peer = pair.workspace.read(cx).files[&pair.peer].pane.clone();
        peer.update(cx, |p, cx| p.go_to(pair.temp.path().join("source"), cx));
    });
    pair.release(cx, end);
    pair.rejected(cx, "same directory");
}

#[gpui_kit::test]
async fn file_drag_rejects_non_file_offline_read_only_and_preview_targets(cx: &mut TestAppContext) {
    use std::sync::atomic::{AtomicBool, Ordering};

    let pair = Pair::open(cx).await;
    let other = pair.alternate;
    for terminal in [true, false] {
        pair.workspace.update(cx, |w, cx| {
            let slot = w.files.get_mut(&other).unwrap();
            slot.terminal_tab = terminal;
            slot.resume = (!terminal).then_some(Resume::Server {
                profile: Some(1),
                terminal: false,
                files: true,
                folder: None,
                caption: None,
                plugin: None,
            });
            cx.notify();
        });
        let end = pair.start(cx, ("tab", other));
        pair.release(cx, end);
        pair.rejected(
            cx,
            if terminal {
                "terminal"
            } else {
                "offline server"
            },
        );
    }
    // The target can disconnect after the pointer has reached a valid tab.
    let closed = Arc::new(AtomicBool::new(false));
    pair.workspace.update(cx, |w, cx| {
        let slot = w.files.get_mut(&other).unwrap();
        slot.resume = None;
        slot.session = Some(Live::for_test_connection(
            "files",
            slot.pane.read(cx).folder().clone(),
            closed.clone(),
        ));
        cx.notify();
    });
    let end = pair.start(cx, ("tab", other));
    closed.store(true, Ordering::Relaxed);
    pair.release(cx, end);
    pair.rejected(cx, "connection lost during drag");
    let read_only = pair.frame(cx, |win, cx| {
        pair.workspace.update(cx, |w, cx| {
            w.create_tab(
                pair.peer,
                Some(Location {
                    source: Arc::new(ReadOnly),
                    path: "/archive".into(),
                }),
                win,
                cx,
            );
            let id = w.active;
            w.select_tab(pair.peer, win, cx);
            w.select_tab(0, win, cx);
            id
        })
    });
    let end = pair.start(cx, ("tab", read_only));
    pair.release(cx, end);
    pair.rejected(cx, "read-only destination");
    let end = pair.frame(cx, |win, cx| {
        // Quick view replaces the entire neighboring file pane, including
        // the drop region. Keep its physical center before opening the view.
        let center = win.find(("body", pair.peer)).bounds().center();
        win.click(Arc::<Path>::from(pair.temp.path().join("source/a.txt")), cx);
        win.press("ctrl-q", cx);
        win.render_frame(cx);
        assert!(
            pair.workspace
                .read(cx)
                .preview
                .as_ref()
                .unwrap()
                .covers(pair.peer)
        );
        center
    });
    pair.start_at(cx, end);
    pair.frame(cx, |win, _| assert!(win.find("preview-close").visible()));
    pair.release(cx, end);
    pair.rejected(cx, "quick preview");
}

#[gpui_kit::test]
async fn file_drag_snapshots_selection_and_rejects_a_changed_source(cx: &mut TestAppContext) {
    let pair = Pair::open(cx).await;
    let target = ("body", pair.peer);
    let end = pair.start(cx, target);
    pair.frame(cx, |win, cx| {
        pair.workspace.update(cx, |w, cx| {
            w.files[&0].pane.update(cx, |p, cx| p.mark_all(cx));
            assert_eq!(w.files[&0].pane.read(cx).selected_items().len(), 2);
            w.select_tab(pair.peer, win, cx);
        });
    });
    pair.release(cx, end);
    pair.frame(cx, |win, cx| {
        assert_eq!(win.find("tx-name").value(), Some("a.txt"));
        assert_eq!(
            win.find("tx-path").value(),
            pair.temp.path().join("target").to_str()
        );
        assert!(win.try_find(("tx-entry", 1usize)).is_none());
        win.press("escape", cx);
    });
    pair.rejected(cx, "cancel after selection changed");
    let end = pair.start(cx, target);
    pair.frame(cx, |_, cx| {
        let pane = pair.workspace.read(cx).files[&0].pane.clone();
        pane.update(cx, |p, cx| p.go_to(pair.temp.path().join("alternate"), cx));
    });
    pair.release(cx, end);
    pair.rejected(cx, "source navigated away");
}

#[gpui_kit::test]
async fn file_drag_does_not_redirect_to_the_tab_exposed_by_close(cx: &mut TestAppContext) {
    let pair = Pair::open(cx).await;
    let end = pair.start(cx, ("body", pair.peer));
    pair.frame(cx, |_, cx| {
        let pane = pair.workspace.read(cx).files[&pair.peer].pane.clone();
        pane.update(cx, |p, cx| p.go_to(pair.temp.path().join("alternate"), cx));
    });
    pair.release(cx, end);
    pair.rejected(cx, "target navigated away");
    let end = pair.start(cx, ("body", pair.peer));
    pair.frame(cx, |win, cx| {
        pair.workspace.update(cx, |w, cx| {
            w.close_tab(pair.peer, win, cx);
            assert!(!w.files.contains_key(&pair.peer));
            assert_eq!(w.groups[&pair.peer].active, pair.alternate);
        });
    });
    pair.release(cx, end);
    pair.rejected(cx, "closed target");
}

#[gpui_kit::test]
async fn file_drag_outlines_target_before_release_and_retains_the_exact_tab(
    cx: &mut TestAppContext,
) {
    use gpui_kit::component::ActiveTheme;
    let pair = Pair::open(cx).await;
    let end = pair.start(cx, ("body", pair.peer));
    pair.frame(cx, |win, cx| {
        let bounds = win
            .find(("body", pair.peer))
            .bounds()
            .scale(win.scale_factor());
        assert!(
            win.painted_quads().iter().any(|q| {
                q.border_color == cx.theme().primary
                    && q.bounds.contains(&bounds.center())
                    && (q.bounds.size.height.as_f32() - bounds.size.height.as_f32()).abs() < 3.
            }),
            "no target outline"
        );
        assert!(!win.has_active_dialog(cx));
    });
    pair.release(cx, end);
    pair.frame(cx, |win, cx| {
        assert!(win.has_active_dialog(cx));
        win.press("escape", cx);
    });
    let clone = pair.frame(cx, |win, cx| {
        pair.workspace.update(cx, |w, cx| {
            w.files.get_mut(&pair.peer).unwrap().title = Some("first target".into());
            w.files.get_mut(&0).unwrap().title = Some("from here".into());
            w.create_tab(pair.peer, None, win, cx);
            let id = w.active;
            w.files.get_mut(&id).unwrap().title = Some("exact target".into());
            w.select_tab(pair.peer, win, cx);
            w.select_tab(0, win, cx);
            id
        })
    });
    let end = pair.start(cx, ("tab", clone));
    pair.release(cx, end);
    pair.frame(cx, |win, cx| {
        assert_eq!(win.find("tx-destination").label(), Some("exact target"));
        assert!(
            win.find("tx-source")
                .label()
                .unwrap()
                .starts_with("from here")
        );
        win.press("escape", cx);
    });
}
