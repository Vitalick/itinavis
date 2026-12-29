use super::*;
use gpui_kit::{App, OperatingSystem, Window};

impl FocusedTerminal {
    pub(super) fn interact(
        &self,
        cx: &mut TestAppContext,
        action: impl FnOnce(&mut Window, &mut App),
    ) {
        cx.update_window(self.window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn modifiers(&self, cx: &mut TestAppContext, modifiers: gpui_kit::Modifiers) {
        self.interact(cx, |win, cx| {
            win.dispatch_event(
                gpui_kit::PlatformInput::ModifiersChanged(gpui_kit::ModifiersChangedEvent {
                    modifiers,
                    capslock: gpui_kit::Capslock { on: false },
                }),
                cx,
            );
        });
    }
}

#[gpui_kit::test]
async fn tab_cycle_continues_across_shell_and_files_until_control_up(cx: &mut TestAppContext) {
    let t = focused_terminal(cx, OperatingSystem::Windows).await;
    let owner = cx.update(|cx| t.shell.read(cx).owner.upgrade().unwrap());
    let (shell, a, b) = cx
        .update_window(t.window, |_, win, cx| {
            owner.update(cx, |w, cx| {
                let shell = w.active;
                let folder = w.active_pane(cx).folder().clone();
                w.create_tab(shell, Some(folder.clone()), win, cx);
                let a = w.active;
                w.create_tab(a, Some(folder), win, cx);
                let b = w.active;
                w.select_tab(shell, win, cx);
                (shell, a, b)
            })
        })
        .unwrap();
    let press = |cx: &mut TestAppContext, key, expected| {
        t.interact(cx, |win, cx| win.press(key, cx));
        cx.update(|cx| assert_eq!(owner.read(cx).active, expected, "{key}"));
    };
    press(cx, "ctrl-tab", shell);
    assert_eq!(t.received.try_recv().unwrap(), b"\t");
    press(cx, "ctrl-shift-tab", a);
    press(cx, "ctrl-shift-tab", b);
    t.modifiers(cx, gpui_kit::Modifiers::control());
    press(cx, "ctrl-tab", shell);
    press(cx, "ctrl-tab", a);
    t.modifiers(cx, Default::default());
    press(cx, "ctrl-tab", b);
    press(cx, "ctrl-tab", shell);
    press(cx, "ctrl-tab", a);
    press(cx, "ctrl-shift-tab", shell);
    assert!(t.received.is_empty());
    t.modifiers(cx, Default::default());
    press(cx, "ctrl-tab", shell);
    assert_eq!(t.received.try_recv().unwrap(), b"\t");
    t.interact(cx, |win, cx| win.click(("tab", b), cx));
    cx.update(|cx| assert_eq!(owner.read(cx).active, b));

    // The same focused shell must switch to file-tab shortcuts at EOF.
    t.interact(cx, |win, cx| {
        owner.update(cx, |w, cx| w.select_tab(shell, win, cx))
    });
    t._live.close();
    cx.run_until_parked();
    t.modifiers(cx, Default::default());
    press(cx, "ctrl-tab", a);
    press(cx, "ctrl-shift-tab", shell);
    t.modifiers(cx, Default::default());
    press(cx, "ctrl-shift-tab", b);
    assert!(t.received.is_empty());
}

#[gpui_kit::test]
async fn shift_tab_leaves_terminal_and_tab_returns_from_files(cx: &mut TestAppContext) {
    let t = focused_terminal(cx, OperatingSystem::Linux).await;
    let owner = cx.update(|cx| t.shell.read(cx).owner.upgrade().unwrap());
    let (shell, other) = cx
        .update_window(t.window, |_, win, cx| {
            owner.update(cx, |w, cx| {
                let shell = w.active;
                let folder = w.active_pane(cx).folder().clone();
                w.create_tab(shell, Some(folder), win, cx);
                w.split(crate::SplitAxis::Columns, win, cx);
                let other = w.active;
                w.select_tab(shell, win, cx);
                (shell, other)
            })
        })
        .unwrap();
    t.modifiers(cx, gpui_kit::Modifiers::shift());
    for expected in [other, shell, other] {
        t.interact(cx, |win, cx| win.press("shift-tab", cx));
        cx.update(|cx| assert_eq!(owner.read(cx).active, expected));
    }
    t.modifiers(cx, Default::default());
    t.interact(cx, |win, cx| win.press("tab", cx));
    cx.update(|cx| assert_eq!(owner.read(cx).active, shell));
    t.interact(cx, |win, cx| win.press("tab", cx));
    assert_eq!(t.received.try_recv().unwrap(), b"\t");
    t.interact(cx, |win, cx| win.press("shift-tab", cx));
    t.modifiers(cx, Default::default());
    t.interact(cx, |win, cx| {
        assert!(owner.read(cx).focus.is_focused(win));
        win.press("shift-tab", cx);
        assert_eq!(owner.read(cx).active, other);
        assert!(!owner.read(cx).focus.is_focused(win));
        owner.update(cx, |w, cx| w.select_tab(shell, win, cx));
    });
    for (key, byte) in [("ctrl-f", 6), ("ctrl-r", 18)] {
        t.interact(cx, |win, cx| win.press(key, cx));
        assert_eq!(t.received.try_recv().unwrap(), [byte]);
    }
    t.interact(cx, |win, cx| win.press("ctrl-shift-f", cx));
    cx.update(|cx| assert!(t.shell.read(cx).search.visible));
    t.interact(cx, |win, cx| win.press("escape", cx));
    cx.update(|cx| assert!(!t.shell.read(cx).search.visible));
    t.interact(cx, |win, cx| {
        owner.update(cx, |w, cx| w.perform(crate::menus::Item::FindText, win, cx));
    });
    cx.update(|cx| assert!(t.shell.read(cx).search.visible));
    assert!(t.received.is_empty());
}

#[gpui_kit::test]
async fn mac_command_tab_when_delivered_cycles_in_both_tab_types(cx: &mut TestAppContext) {
    let t = focused_terminal(cx, OperatingSystem::Mac).await;
    let owner = cx.update(|cx| t.shell.read(cx).owner.upgrade().unwrap());
    let shell = cx
        .update_window(t.window, |_, win, cx| {
            owner.update(cx, |w, cx| {
                let shell = w.active;
                let folder = w.active_pane(cx).folder().clone();
                w.create_tab(shell, Some(folder), win, cx);
                shell
            })
        })
        .unwrap();
    for key in ["cmd-tab", "ctrl-tab"] {
        t.interact(cx, |win, cx| win.press(key, cx));
        cx.update(|cx| assert_eq!(owner.read(cx).active, shell));
        t.interact(cx, |win, cx| win.press(key, cx));
        cx.update(|cx| assert_ne!(owner.read(cx).active, shell));
    }
    t.interact(cx, |win, cx| win.press("cmd-tab", cx));
    t.interact(cx, |win, cx| win.press("cmd-f", cx));
    cx.update(|cx| assert!(t.shell.read(cx).search.visible));
    assert!(t.received.is_empty());
}
