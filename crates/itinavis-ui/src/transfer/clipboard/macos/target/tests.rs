use super::*;
use crate::transfer::notifications::{OutgoingFiles, wait_for, workspace};
use gpui_kit::{
    AppContext, MouseButton, TestAppContext,
    component::WindowExt,
    test::{TestEventExt, TestWindowExt},
};
use itinavis_files::{LocalFiles, Location};
use itinavis_files_ui::ExternalHover;
use std::{fs, path::Path, sync::Arc};

#[test]
fn file_drag_finder_defaults_and_modifiers() {
    use FileDropAction::{Copy, Link, Move};
    let all = Operation::Copy | Operation::Move | Operation::Link | Operation::Generic;
    for flags in [Flags::empty(), Flags::Control, Flags::Shift] {
        assert_eq!(requested(flags, all, true), Some((Move, Operation::Move)));
        assert_eq!(requested(flags, all, false), Some((Copy, Operation::Copy)));
    }
    for same in [false, true] {
        assert_eq!(
            requested(Flags::Option, all, same),
            Some((Copy, Operation::Copy))
        );
        assert_eq!(
            requested(Flags::Command, all, same),
            Some((Move, Operation::Move))
        );
        assert_eq!(
            requested(Flags::Command | Flags::Option, all, same),
            Some((Link, Operation::Link))
        );
        assert_eq!(requested(Flags::Option, Operation::Move, same), None);
        assert_eq!(requested(Flags::Command, Operation::Copy, same), None);
    }
    assert_eq!(
        requested(Flags::empty(), Operation::Copy, true),
        Some((Copy, Operation::Copy))
    );
}

#[test]
fn file_drag_checks_every_source_volume_and_the_destination() {
    let temp = crate::tests::unlinked_tempdir();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let symlink = temp.path().join("link");
    std::os::unix::fs::symlink("/dev/null", &symlink).unwrap();
    let paths = [symlink, temp.path().join("file")];
    let files = DragFiles {
        selection: Selection::new(ExternalPaths(paths.clone().into_iter().collect())),
        source_volume: OnceCell::new(),
        last_folder: RefCell::default(),
    };
    // macOS mounts devfs separately. No writes to that volume are needed.
    assert!(files.same_volume(&paths, &local));
    assert!(!files.same_volume(&paths, &local.at("/dev".into())));
    assert!(!files.same_volume(&paths, &local.at(temp.path().join("unavailable"))));
    assert!(files.same_volume(&paths, &local));
    assert_eq!(source_volume(&[paths[0].clone(), "/dev/null".into()]), None);
    assert_eq!(source_volume(&[]), None);
}

enum Origin {
    External,
    SamePane,
    OtherPane,
    OtherWindow,
}

#[gpui_kit::test]
async fn file_drag_within_brief_list(cx: &mut TestAppContext) {
    check_drop(cx, Origin::SamePane).await;
}

#[gpui_kit::test]
async fn file_drag_external_urls(cx: &mut TestAppContext) {
    check_drop(cx, Origin::External).await;
}

#[gpui_kit::test]
async fn file_drag_between_panes(cx: &mut TestAppContext) {
    check_drop(cx, Origin::OtherPane).await;
}

#[gpui_kit::test]
async fn file_drag_between_windows(cx: &mut TestAppContext) {
    check_drop(cx, Origin::OtherWindow).await;
}

async fn check_drop(cx: &mut TestAppContext, origin: Origin) {
    let temp = crate::tests::unlinked_tempdir();
    let folder = |name: &str| {
        let path = temp.path().join(name);
        fs::create_dir(&path).unwrap();
        Location {
            source: Arc::new(LocalFiles),
            path,
        }
    };
    let pane = folder("pane");
    let same_pane = matches!(origin, Origin::SamePane);
    let source = if same_pane {
        pane.clone()
    } else {
        folder("source")
    };
    let child = folder("pane/child");
    let tab = folder("tab");
    let name = "тест #1.txt";
    let file = source.path.join(name);
    fs::write(&file, b"original").unwrap();
    let (window, owner) = workspace(cx, &pane).await;
    let inactive = cx
        .update_window(window, |_, win, cx| {
            cx.set_global(OutgoingFiles::default());
            owner.update(cx, |w, cx| {
                w.settings.show_tabs = true;
                w.settings.tab_bar.hide_single = false;
                if same_pane {
                    w.files[&0].pane.update(cx, |p, cx| p.set_brief(true, cx));
                }
                if matches!(origin, Origin::OtherPane) {
                    let peer = w.split_leaf(0, itinavis::Axis::Columns);
                    w.add_files(peer, source.clone(), win, cx);
                }
                w.create_tab(0, Some(tab.clone()), win, cx);
                let inactive = w.active;
                w.select_tab(0, win, cx);
                inactive
            })
        })
        .unwrap();
    let sender = match origin {
        Origin::External => None,
        Origin::SamePane | Origin::OtherPane => Some((window, owner.clone())),
        Origin::OtherWindow => Some(
            cx.update(|cx| Workspace::workspace_window(source, cx))
                .await
                .unwrap(),
        ),
    };
    cx.run_until_parked();
    let board = NSPasteboard::pasteboardWithUniqueName();
    super::super::write_paths(&board, std::slice::from_ref(&file)).unwrap();
    let receiver = cx
        .update_window(window, |_, win, cx| Destination {
            target: FileTarget::new(win.to_async(cx), owner.downgrade()),
            files: Default::default(),
        })
        .unwrap();
    let link = Flags::Command | Flags::Option;
    for (dest, flags, effect, confirm) in [
        (&tab, Flags::Command, Operation::Generic, false),
        (&pane, Flags::Option, Operation::Copy, true),
        (&child, link, Operation::Link, false),
        (&child, link, Operation::Link, true),
        (&tab, Flags::empty(), Operation::Move, true),
    ] {
        if same_pane && effect == Operation::Copy {
            continue;
        }
        let mut last_move = None;
        if let Some((from, workspace)) = &sender {
            cx.update_window(*from, |_, win, cx| {
                win.render_frame(cx);
                let start = win
                    .find(Arc::<Path>::from(file.as_path()))
                    .bounds()
                    .center();
                win.pointer_move(start, None, cx);
                win.pointer_down(start, MouseButton::Left, cx);
                let position = start + point(px(16.), px(0.));
                win.pointer_move(position, Some(MouseButton::Left), cx);
                last_move = Some((*from, position));
            })
            .unwrap();
            cx.run_until_parked();
            assert!(cx.update(|cx| workspace.read(cx).drag_origin.is_some()));
        }
        let at = cx
            .update_window(window, |_, win, cx| {
                win.render_frame(cx);
                match effect {
                    Operation::Copy => win.find(("body", 0usize)).bounds().center(),
                    Operation::Link => win
                        .find(Arc::<Path>::from(child.path.as_path()))
                        .bounds()
                        .center(),
                    _ => win.find(("tab", inactive)).bounds().center(),
                }
            })
            .unwrap();
        receiver.enter(&board);
        let all = Operation::Copy | Operation::Move | Operation::Link | Operation::Generic;
        assert_eq!(
            receiver.update_drag(at, Flags::empty(), all, false),
            Operation::Move
        );
        // Leaving the window cancels this destination, but the same
        // AppKit session may return with a different modifier held.
        receiver.cancel_drag();
        assert_eq!(
            receiver.update_drag(at, Flags::empty(), all, true),
            Operation::None
        );
        cx.update_window(window, |_, win, cx| {
            assert!(!win.has_active_dialog(cx));
        })
        .unwrap();
        receiver.enter(&board);
        assert_eq!(
            receiver.update_drag(at, Flags::Control, all, false),
            Operation::Move
        );
        // The last modifier change can arrive at release, without a mouse move.
        assert_eq!(
            receiver.update_drag(at, Flags::Option, Operation::Copy, false),
            Operation::Copy
        );
        if let Some((from, position)) = last_move {
            // GPUI's autoscroll timer replays the source move every 16 ms
            // while AppKit is tracking a stationary pointer over the target.
            cx.update_window(from, |_, win, cx| {
                for _ in 0..3 {
                    win.pointer_move(position, Some(MouseButton::Left), cx);
                    assert_eq!(ExternalHover::destination(cx).unwrap().1.path, dest.path);
                    assert_eq!(ExternalHover::action(cx), Some(FileDropAction::Copy));
                    if from == window {
                        assert_eq!(win.mouse_position(), at);
                    }
                }
            })
            .unwrap();
            assert_eq!(
                receiver.update_drag(at, Flags::Command, Operation::Move, false),
                Operation::Move
            );
        }
        assert_eq!(
            receiver.update_drag(at, Flags::Command, Operation::Copy, false),
            Operation::None
        );
        let allowed = if flags.is_empty() { all } else { effect };
        assert_eq!(receiver.update_drag(at, flags, allowed, true), effect);
        assert_eq!(
            receiver.update_drag(at, flags, effect, true),
            Operation::None
        );
        cx.run_until_parked();
        if let Some((_, workspace)) = &sender {
            workspace.update(cx, |w, _| w.drag_origin = None);
        }
        let output = dest.path.join(name);
        assert_eq!(fs::read(&file).unwrap(), b"original");
        assert!(!output.exists());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.has_active_dialog(cx));
            assert_eq!(win.find("ok").focused(), Some(true));
            if effect == Operation::Link {
                let ok = win.find("ok");
                assert_eq!(
                    ok.label(),
                    Some(itinavis::label("transfer.symlink").as_str())
                );
            } else {
                assert_eq!(win.find("tx-path").value(), dest.path.to_str());
            }
            if confirm && effect == Operation::Copy {
                win.click("ok", cx);
            } else {
                win.press(if confirm { "enter" } else { "escape" }, cx);
            }
        })
        .unwrap();
        wait_for(cx, &owner, |w| !w.transfers.busy());
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(
                !win.has_active_dialog(cx),
                "dialog still open for {effect:?}"
            );
        })
        .unwrap();
        assert_eq!(file.exists(), !confirm || effect != Operation::Move);
        assert_eq!(output.exists(), confirm, "unexpected result at {output:?}");
        if confirm {
            assert_eq!(fs::read(&output).unwrap(), b"original");
            assert_eq!(output.is_symlink(), effect == Operation::Link);
            if output.is_symlink() {
                assert_eq!(fs::read_link(output).unwrap(), file);
            }
        }
        // Let the closed review restore focus before the next gesture.
        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
    }
    board.clearContents();
}
