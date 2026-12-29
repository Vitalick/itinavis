use super::*;
use gpui_kit::{
    AnyWindowHandle, App, Modifiers, MouseButton, OperatingSystem, Point, Window, point,
    test::TestEventExt,
};

fn start_drag(win: &mut Window, handle: (&'static str, usize), cx: &mut App) {
    let press = win.find(handle).bounds().center();
    win.simulate_mouse_move(press, cx);
    win.pointer_down(press, MouseButton::Left, cx);
    win.pointer_move(press + point(px(12.), px(0.)), Some(MouseButton::Left), cx);
    assert!(cx.has_active_drag(), "{handle:?}");
}

fn drop_in(window: AnyWindowHandle, position: Point<gpui_kit::Pixels>, cx: &mut TestAppContext) {
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.pointer_move(position, Some(MouseButton::Left), cx);
        win.pointer_up(position, MouseButton::Left, cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(!cx.has_active_drag()));
}

#[gpui_kit::test]
async fn terminal_and_files_round_trip_through_a_new_empty_window(cx: &mut TestAppContext) {
    for (handle, count) in [("tab", 1), ("tab", 2), ("grip", 3)] {
        let terminal = focused_terminal(cx, OperatingSystem::Windows).await;
        terminal
            ._live
            .try_send(b"original output".to_vec())
            .unwrap();
        let owner = cx.update(|cx| terminal.shell.read(cx).owner.upgrade().unwrap());
        terminal.interact(cx, |win, cx| {
            owner.update(cx, |w, cx| {
                let folder = w.active_pane(cx).folder().clone();
                w.create_tab(0, Some(folder.clone()), win, cx);
                w.create_tab(1, Some(folder), win, cx);
                w.split(crate::SplitAxis::Columns, win, cx);
                w.select_tab(0, win, cx);
            });
            win.render_frame(cx);
            win.press("ctrl-alt-n", cx);
        });
        let receiver = cx.update(|cx| {
            Workspace::workspaces(cx)
                .find(|w| w != &owner && w.read(cx).files.is_empty())
                .unwrap()
        });
        let window = cx.update(|cx| {
            receiver.update(cx, |w, cx| {
                w.settings.tab_bar.hide_single = true;
                cx.notify();
                w.handle
            })
        });
        let original = cx.update(|cx| {
            (0..count)
                .map(|id| owner.read(cx).files[&id].pane.entity_id())
                .collect::<Vec<_>>()
        });
        for cancel in [true, false] {
            terminal.interact(cx, |win, cx| {
                win.activate_window();
                if count == 2 && cancel {
                    win.click_with_modifiers(("tab", 1usize), Modifiers::shift(), cx);
                    win.render_frame(cx);
                }
                start_drag(win, (handle, 0), cx);
            });
            if cancel {
                terminal.interact(cx, |win, cx| win.press("escape", cx));
                cx.update(|cx| {
                    assert!(!cx.has_active_drag());
                    assert!(receiver.read(cx).files.is_empty());
                    assert_eq!(owner.read(cx).groups[&0].tabs, [0, 1, 2]);
                });
            } else {
                drop_in(window, point(px(65.), px(125.)), cx);
            }
        }
        let check = |w: &Workspace, cx: &App| {
            let group = &w.groups[&w.group(w.active)];
            assert_eq!(group.active, group.tabs[0]);
            assert_eq!(
                group
                    .tabs
                    .iter()
                    .map(|t| w.files[t].pane.entity_id())
                    .collect::<Vec<_>>(),
                original
            );
            assert_eq!(w.shell().as_ref(), Some(&terminal.shell));
            assert!(
                terminal
                    .shell
                    .read(cx)
                    .parser
                    .screen()
                    .contents()
                    .contains("original output")
            );
        };
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let w = receiver.read(cx);
            check(w, cx);
            let name = if count == 1 { "tab-hidden" } else { handle };
            start_drag(win, (name, w.active), cx);
        })
        .unwrap();
        let edge = cx
            .update_window(terminal.window, |_, win, cx| {
                win.render_frame(cx);
                let w = owner.read(cx);
                let pane = win.find(("body", w.group(w.active))).bounds();
                point(pane.center().x, pane.bottom() - px(16.))
            })
            .unwrap();
        drop_in(terminal.window, edge, cx);
        terminal.interact(cx, |win, cx| {
            check(owner.read(cx), cx);
            assert!(receiver.read(cx).files.is_empty());
            win.press("a", cx);
        });
        assert_eq!(terminal.received.try_recv().unwrap(), b"a");
    }
}
