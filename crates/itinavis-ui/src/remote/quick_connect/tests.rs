use super::{Kind, Mode, Protocol, StreamKind, parse_address, parse_ssh_address};
use crate::{Arc, LocalFiles, Location, Workspace, bind_keys, menus};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
#[test]
fn quick_connect_parses_host_without_accepting_passwords() {
    let a = parse_address("dev@host.example:2222").unwrap();
    assert_eq!(
        (a.user.as_str(), a.host.as_str(), a.port, a.kind),
        ("dev", "host.example", 2222, Kind::Ssh(Mode::Terminal))
    );
    let a = parse_address("sftp://dev@[::1]:2200").unwrap();
    assert_eq!(a.kind, Kind::Ssh(Mode::Files));
    assert_eq!(a.host, "::1");
    assert_eq!(
        parse_ssh_address("sftp://dev@[::1]:2200").unwrap(),
        (Mode::Files, "::1".into(), "dev".into(), 2200)
    );
    for (address, protocol, port) in [
        ("tcp://host:2020", Protocol::Raw, 2020),
        ("telnet://host", Protocol::Telnet, 23),
        ("telnets://host", Protocol::TelnetTls, 992),
    ] {
        let parsed = parse_address(address).unwrap();
        assert_eq!(parsed.kind, Kind::Stream(StreamKind::Tcp(protocol)));
        assert_eq!(parsed.port, port);
        assert!(parse_ssh_address(address).is_err());
    }
    for bad in [
        "u:p@host",
        "ssh://u:p@host",
        "https://host",
        "host:0",
        "host:70000",
        "host:+22",
        "telnet://user@host",
        "a@@b",
    ] {
        assert!(parse_address(bad).is_err());
    }
}

#[gpui_kit::test]
async fn quick_connect_streams_share_the_protocol_picker_and_keep_their_settings(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::init_workspace(folder, true, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1100.), px(760.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        win.render_frame(cx);
        assert!(win.try_find("empty-stream").is_none());
        win.click("enter-host", cx);
        win.input("telnets://vm.test", cx);
        win.click("empty-ssh", cx);
        win.render_frame(cx);
        assert_eq!(win.find("quick-protocol").label(), Some("Telnet/TLS"));
        assert_eq!(win.find("ssh.host").value(), Some("vm.test"));
        assert_eq!(win.find("ssh.port").value(), Some("992"));
    })
    .unwrap();
    let mut edited_speed = false;
    for kind in StreamKind::ALL.into_iter().chain([StreamKind::Serial]) {
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("quick-protocol", cx);
            win.render_frame(cx);
            let mut menu = win.within("popup-menu");
            let item = menu.find_by_label(kind.name());
            menu.click(item.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.find("quick-protocol").label(), Some(kind.name()));
            for id in ["terminal.emulation", "stream.ending", "quick-startup", "ok"] {
                assert!(win.find(id).visible(), "{id}");
            }
            assert!(win.try_find("ssh.user").is_none());
            assert!(win.try_find("quick-save").is_none());
            assert!(win.try_find("quick-tab").is_none());
            match kind {
                StreamKind::Tcp(protocol) => {
                    let port = match protocol {
                        Protocol::TelnetTls => "992",
                        Protocol::Telnet => "23",
                        Protocol::Raw => "",
                    };
                    assert_eq!(win.find("ssh.host").value(), Some("vm.test"));
                    assert_eq!(win.find("ssh.port").value(), Some(port));
                }
                StreamKind::Serial => {
                    assert!(win.try_find("ssh.host").is_none());
                    for id in [
                        "stream.device",
                        "stream.bits",
                        "stream.parity",
                        "stream.stop",
                        "stream.flow",
                    ] {
                        assert!(win.find(id).visible(), "{id}");
                    }
                    if !edited_speed {
                        assert_eq!(win.find("stream.speed").value(), Some("115200"));
                        win.click("stream.speed", cx);
                        win.press(crate::tests::SELECT_ALL_TEXT, cx);
                        win.input("9600", cx);
                        edited_speed = true;
                    }
                    win.render_frame(cx);
                    assert_eq!(win.find("stream.speed").value(), Some("9600"));
                }
                StreamKind::Pipe => {
                    assert!(win.try_find("ssh.host").is_none());
                    assert_eq!(
                        win.find("stream.pipe").value(),
                        Some(itinavis_local::transport::PIPE_PREFIX)
                    );
                    win.click("ok", cx);
                    win.render_frame(cx);
                    assert!(win.find("stream.pipe").visible());
                }
            }
            assert!(workspace.read(cx).server_queue.is_empty());
            assert!(workspace.read(cx).files.is_empty());
        })
        .unwrap();
    }
    cx.update_window(window, |_, win, cx| {
        win.click("cancel", cx);
        win.render_frame(cx);
        assert_eq!(win.find("enter-host").value(), Some("telnets://vm.test"));
        assert!(win.try_find("quick-protocol").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn quick_connect_raw_tcp_keeps_the_restored_local_tab(cx: &mut TestAppContext) {
    // The local stream worker notifies the terminal from its own thread.
    cx.background_executor.allow_parking();
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("tcp://{}", listener.local_addr().unwrap());
    let original = cx
        .update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                let slot = w.files.get_mut(&w.active).unwrap();
                slot.terminal_tab = true;
                slot.resume = Some(crate::tabs::Resume::Local {
                    program: "test".into(),
                    folder: None,
                    emulation: Default::default(),
                    missing: false,
                });
                w.connection_form_at(w.active, None, &address, win, cx);
                w.active
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.files.len(), 2, "{:?}", w.notice);
        assert_ne!(w.active, original);
        assert!(matches!(
            w.files[&original].resume,
            Some(crate::tabs::Resume::Local { .. })
        ));
        assert!(w.files[&original].shell.is_none());
        assert_eq!(w.shell().unwrap().read(cx).stream_protocol(), Some("TCP"));
    });
}

#[gpui_kit::test]
async fn both_connection_actions_keep_the_split_requested_by_the_tab_menu(cx: &mut TestAppContext) {
    use super::{Destination, SplitAxis};
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1260.), px(860.)));
    cx.run_until_parked();
    for (action, axis) in [
        ("ssh.sidebar.quick_connect", SplitAxis::Columns),
        ("ssh.quick.connect", SplitAxis::Rows),
    ] {
        let anchor = cx
            .update_window(window, |_, win, cx| {
                workspace.update(cx, |w, cx| {
                    w.connecting = true;
                    w.choose_tab(w.active, Some(axis), win, cx);
                    w.active
                })
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click((action, anchor), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if action == "ssh.sidebar.quick_connect" {
                assert!(win.find("enter-host-dialog").visible());
                win.input("dev@", cx);
                win.press("enter", cx);
            } else {
                assert!(win.find("quick-protocol").visible());
                win.input("vm.test", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        if action == "ssh.sidebar.quick_connect" {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                assert!(win.find("quick-dialog-error").visible());
                assert!(workspace.read(cx).server_queue.is_empty());
                win.press(crate::tests::SELECT_ALL_TEXT, cx);
                win.input("dev@vm.test", cx);
                win.press("enter", cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            if action == "ssh.sidebar.quick_connect" {
                assert!(win.try_find("quick-protocol").is_none());
            } else {
                assert!(workspace.read(cx).server_queue.is_empty());
                assert!(win.try_find("quick-tab").is_none());
                win.click("ok", cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        workspace.update(cx, |w, _| {
            let request = w.server_queue.pop_front().unwrap();
            assert_eq!(request.anchor, anchor);
            assert!(request.target == Destination::Split(axis));
            assert_eq!(request.options.host, "vm.test");
            assert_eq!(request.options.port, 22);
            if action == "ssh.sidebar.quick_connect" {
                assert_eq!(request.options.user, "dev");
                assert_eq!(request.prefs.mode, Some(Mode::Terminal));
                assert!(request.profile.is_none());
            }
        });
    }
}

#[gpui_kit::test]
async fn quick_connect_queues_directly_while_the_form_waits_for_confirmation(
    cx: &mut TestAppContext,
) {
    crate::tests::use_window_menu(cx);
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1750.), px(860.)));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.connecting = true;
            w.manage_credentials(win, cx);
        });
        win.render_frame(cx);
        win.click("access-add", cx);
        win.render_frame(cx);
        for (id, text) in [("account-title", "Developer"), ("account-user", "dev")] {
            win.click(id, cx);
            win.input(text, cx);
        }
        win.click("account-save", cx);
        win.render_frame(cx);
        assert!(win.find(("access-row", 0usize)).visible());
        win.click("access-close", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("enter-host").is_none());
        w.update(cx, |w, cx| w.perform(menus::Item::EnterHost, win, cx));
        win.render_frame(cx);
        assert!(win.find("enter-host-dialog").visible());
        win.press("enter", cx);
        win.render_frame(cx);
        assert!(win.find("enter-host-dialog").visible());
        win.press("escape", cx);
        win.render_frame(cx);
        assert!(win.try_find("enter-host-dialog").is_none());
        win.press("alt-r", cx);
        win.render_frame(cx);
        assert!(win.try_find("enter-host-dialog").is_none());
        assert!(win.try_find("quick-protocol").is_none());
        win.press("alt-shift-q", cx);
        win.render_frame(cx);
        assert!(win.find("quick-protocol").visible());
        win.press("escape", cx);
        win.render_frame(cx);
        win.press("alt-q", cx);
        win.render_frame(cx);
        assert!(win.find("enter-host-dialog").visible());
        assert!(win.try_find("quick-protocol").is_none());
        win.input("sftp://host.test:2022", cx);
        win.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("quick-protocol").is_none());
        w.update(cx, |w, cx| {
            let req = w.server_queue.pop_front().unwrap();
            assert_eq!(req.options.host, "host.test");
            assert_eq!(req.options.port, 2022);
            assert_eq!(req.prefs.mode, Some(Mode::Files));
            assert!(req.profile.is_none());
            w.connection_form_at(w.active, None, "sftp://host.test:2022", win, cx);
        });
        win.render_frame(cx);
        assert!(w.read(cx).server_queue.is_empty());
        assert_eq!(win.find("ssh.host").value(), Some("host.test"));
        assert_eq!(win.find("ssh.port").value(), Some("2022"));
        win.click("quick-account", cx);
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let account = menu.find_by_label("Developer · dev");
        menu.click(account.path().last().unwrap().clone(), cx);
        win.render_frame(cx);
        assert!(win.try_find("ssh.user").is_none());
        win.click("quick-save", cx);
        win.click("ok", cx);
    })
    .unwrap();
    cx.run_until_parked();
    w.update(cx, |w, _| {
        let req = w.server_queue.pop_front().unwrap();
        assert_eq!(req.options.host, "host.test");
        assert_eq!(req.options.user, "dev");
        assert_eq!(req.options.port, 2022);
        assert_eq!(req.prefs.mode, Some(Mode::Files));
        assert!(req.profile.is_some());
    });
}
