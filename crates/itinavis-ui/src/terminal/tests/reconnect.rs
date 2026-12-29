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
async fn restart_keeps_saved_ssh_terminals_in_both_panes_after_disconnect(cx: &mut TestAppContext) {
    use crate::{SplitAxis, tabs::Resume};
    let (term, owner) = ssh_terminal(cx, Some(1)).await;
    let (input, _received) = async_channel::unbounded();
    let (_live, output) = async_channel::unbounded();
    let right = cx
        .update_window(term.window, |_, win, cx| {
            owner.update(cx, |w, cx| {
                w.secondary_window = false;
                w.settings.select_opening(None);
                w.settings.save().unwrap();
                let right = w.split_leaf(0, SplitAxis::Columns);
                w.add_files(right, terminal_location(), win, cx);
                for (id, profile) in [(0, 2), (right, 3), (right, 4)] {
                    let tab = if profile == 3 {
                        id
                    } else {
                        w.create_tab(id, Some(terminal_location()), win, cx);
                        w.active
                    };
                    let mut live = Live::for_test("fixture", terminal_location());
                    Arc::get_mut(&mut live).unwrap().profile = Some(profile);
                    let workspace = cx.weak_entity();
                    let tty = Loopback {
                        input: input.clone(),
                        output: output.clone(),
                    };
                    let shell = cx.new(|cx| Shell::new(tty, "test".into(), workspace, cx));
                    let slot = w.files.get_mut(&tab).unwrap();
                    slot.session = Some(live);
                    slot.shell = Some(shell);
                    slot.terminal_tab = true;
                }
                w.select_tab(0, win, cx);
                right
            })
        })
        .unwrap();
    term._live.close();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        owner.update(cx, |w, cx| {
            assert!(w.files[&0].connection_lost(cx));
            w.finish_layout(cx);
            assert!(w.settings_error.is_none());
        });
        win.remove_window();
    })
    .unwrap();
    drop(owner);
    cx.run_until_parked();

    // A changed default view must not invalidate an otherwise valid snapshot.
    let mut settings = Settings::read();
    settings.startup.navigation = itinavis_files_ui::Navigation::Tree;
    settings.startup.dual = true;
    settings.save().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: term._dir.path().to_owned(),
    };
    let (window, restored) = cx
        .update(|cx| {
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        restored.update(cx, |w, cx| w.startup(win, cx));
        win.render_frame(cx);
        let w = restored.read(cx);
        assert!(w.restored && !w.connecting && w.server_queue.is_empty());
        assert_eq!(w.layout.panes(), [0, right]);
        assert_eq!(w.active, w.groups[&0].active);
        for (pane, selected, expected) in [(0, 0, [1, 2]), (right, 1, [3, 4])] {
            let group = &w.groups[&pane];
            assert_eq!(group.active, group.tabs[selected]);
            let profiles: Vec<_> = group
                .tabs
                .iter()
                .map(|tab| {
                    let slot = &w.files[tab];
                    assert!(
                        slot.session.is_none() && slot.shell.is_none() && slot.attempt.is_none()
                    );
                    let Some(Resume::Server {
                        profile: Some(id),
                        files: false,
                        terminal: true,
                        ..
                    }) = &slot.resume
                    else {
                        panic!("expected an offline SSH terminal");
                    };
                    *id
                })
                .collect();
            assert_eq!(profiles, expected);
            if itinavis_plugins::enabled(itinavis_plugins::Plugin::Ssh) {
                assert!(win.find(("snapshot-connect", group.active)).visible());
            }
        }
        let next = w.groups[&0].tabs[1];
        win.press("ctrl-tab", cx);
        assert_eq!(restored.read(cx).active, next);
        assert!(!restored.read(cx).connecting);
    })
    .unwrap();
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
        win.press("ctrl-shift-f", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(term.window, |_, win, cx| {
        win.render_frame(cx);
        assert!(!win.has_active_dialog(cx));
        win.click("search-query", cx);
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
