use super::*;
use crate::{
    remote::{Live, channels::terminal_location},
    tabs::TabState,
};
use gpui_kit::{
    Entity, KeyDownEvent, Keystroke, OperatingSystem, PlatformInput, component::WindowExt,
};

async fn ssh_terminal(
    cx: &mut TestAppContext,
    profile: Option<u64>,
) -> (FocusedTerminal, Entity<Workspace>) {
    let term = focused_terminal(cx, OperatingSystem::Windows).await;
    let owner = cx.update(|cx| {
        let owner = term.shell.read(cx).owner.upgrade().unwrap();
        owner.update(cx, |w, cx| {
            let mut session = Live::for_test("fixture", terminal_location());
            Arc::get_mut(&mut session).unwrap().profile = profile;
            w.files.get_mut(&w.active).unwrap().session = Some(session);
            cx.notify();
        });
        owner
    });
    cx.run_until_parked();
    (term, owner)
}

#[gpui_kit::test]
async fn enter_after_ssh_eof_reconnects_only_the_focused_shell(cx: &mut TestAppContext) {
    // Keep the transport alive, as it can still be serving an SFTP tab.
    // A missing saved profile must give the standard error without dialing.
    let (term, owner) = ssh_terminal(cx, Some(u64::MAX)).await;
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("terminal-reconnect-hint").is_none());
        win.press("enter", cx);
        win.press("ctrl-d", cx);
    })
    .unwrap();
    assert_eq!(term.received.try_recv().unwrap(), b"\r");
    assert_eq!(term.received.try_recv().unwrap(), b"\x04");
    term._live.close();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("terminal-session-end").visible());
        assert!(win.find("terminal-reconnect-hint").visible());
        win.press("shift-enter", cx);
        win.press("ctrl-enter", cx);
        win.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: Keystroke::parse("enter").unwrap(),
                is_held: true,
                prefer_character_input: false,
            }),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        assert!(owner.read(cx).notice.is_none());
        owner.update(cx, |w, cx| {
            w.files[&w.active].set_resume_state(Some(TabState::Connecting), cx)
        });
        win.render_frame(cx);
        assert!(win.try_find("terminal-reconnect-hint").is_none());
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        assert!(owner.read(cx).notice.is_none());
        owner.update(cx, |w, cx| w.files[&w.active].set_resume_state(None, cx));
        win.render_frame(cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = owner.read(cx);
        assert_eq!(w.notice, Some(itinavis::label("ssh.error.missing_profile")));
        assert_eq!(w.files.len(), 1);
        assert_eq!(w.files[&w.active].shell.as_ref(), Some(&term.shell));
    });
    assert!(term.received.is_empty());
}

#[gpui_kit::test]
async fn enter_in_the_history_search_does_not_reconnect_a_closed_ssh_shell(
    cx: &mut TestAppContext,
) {
    let (term, owner) = ssh_terminal(cx, Some(u64::MAX)).await;
    term._live.close();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        win.press("ctrl-shift-h", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        win.click("history-query", cx);
        assert!(!term.shell.read(cx).focus.is_focused(win));
        win.input("example", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(owner.read(cx).notice.is_none());
        assert!(term.shell.read(cx).closed);
    });
    assert!(term.received.is_empty());
}

#[gpui_kit::test]
async fn manual_ssh_reconnect_uses_the_existing_server_dialog(cx: &mut TestAppContext) {
    let (term, _owner) = ssh_terminal(cx, None).await;
    term._live.close();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        assert!(term.shell.read(cx).focus.is_focused(win));
        assert!(!win.has_active_dialog(cx));
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.has_active_dialog(cx));
        assert!(!term.shell.read(cx).focus.is_focused(win));
    })
    .unwrap();
    assert!(term.received.is_empty());
}

#[gpui_kit::test]
async fn enter_on_a_closed_local_terminal_does_not_reconnect(cx: &mut TestAppContext) {
    let term = focused_terminal(cx, OperatingSystem::Linux).await;
    term._live.close();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("terminal-session-end").visible());
        assert!(win.try_find("terminal-reconnect-hint").is_none());
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        assert!(term.shell.read(cx).closed);
        assert!(term.shell.read(cx).focus.is_focused(win));
    })
    .unwrap();
    assert!(term.received.is_empty());
}
