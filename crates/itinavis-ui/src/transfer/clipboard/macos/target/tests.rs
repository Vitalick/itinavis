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
        (&tab, Flags::Command, Operation::Generic, true),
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
        assert_eq!(receiver.update_drag(at, flags, effect, true), effect);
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
        assert_eq!(file.exists(), !confirm || effect != Operation::Generic);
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
