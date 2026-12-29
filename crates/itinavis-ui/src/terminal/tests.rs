use super::{Emulation, Session, Shell};
use crate::{Settings, Workspace, bind_keys};
use async_channel::{Receiver, Sender};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::{io, sync::Arc};

#[path = "tests/input.rs"]
mod input;
#[path = "tests/navigation.rs"]
mod navigation;
#[path = "tests/paste.rs"]
mod paste;
#[path = "tests/recipients.rs"]
mod recipients;
#[path = "tests/reconnect.rs"]
mod reconnect;
#[path = "tests/search.rs"]
mod search;
#[path = "tests/throughput.rs"]
mod throughput;
#[path = "tests/window_drag.rs"]
mod window_drag;
#[cfg(windows)]
#[path = "tests/windows.rs"]
mod windows;

const MAC: gpui_kit::PlatformInfo = gpui_kit::PlatformInfo {
    os: gpui_kit::OperatingSystem::Mac,
    target: gpui_kit::PlatformTarget::Native,
};

#[cfg(any(windows, target_os = "linux"))]
impl Shell {
    pub(crate) fn test_ssh_connection() -> itinavis_ssh::Connection {
        use std::env;
        assert_eq!(env::var("ITINAVIS_TEST_SSH_HOST").unwrap(), "127.0.0.1");
        itinavis_ssh::Connection::open(itinavis_ssh::Options {
            host: "127.0.0.1".into(),
            port: env::var("ITINAVIS_TEST_SSH_PORT").unwrap().parse().unwrap(),
            user: env::var("ITINAVIS_TEST_SSH_USER").unwrap(),
            password: env::var("ITINAVIS_TEST_SSH_PASSWORD").unwrap(),
            agent: None,
            private_key: None,
            trusted_fingerprint: None,
            challenges: None,
        })
        .unwrap()
    }
}

struct Loopback {
    input: Sender<Vec<u8>>,
    output: Receiver<Vec<u8>>,
}

#[gpui_kit::test]
async fn session_encoding_converts_cyrillic_in_both_directions_and_keeps_ansi(
    cx: &mut TestAppContext,
) {
    use super::encoding::Encoding;
    let terminal = focused_terminal(cx, MAC.os).await;
    cx.update(|cx| {
        terminal.shell.update(cx, |s, cx| {
            let mut settings = Settings::default();
            settings.terminal_style.options.encoding = Encoding::Windows1251;
            s.configure_new_terminal(&settings, cx);
            s.configure_terminal(&Settings::default(), cx);
            s.send("Привет\r".as_bytes().to_vec(), cx);
        })
    });
    assert_eq!(
        terminal.received.try_recv().unwrap(),
        b"\xcf\xf0\xe8\xe2\xe5\xf2\r"
    );
    terminal
        ._live
        .try_send(b"\x1b[31m\xcf\xf0\xe8\xe2\xe5\xf2\x1b[m".to_vec())
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let screen = terminal.shell.read(cx).parser.screen();
        assert_eq!(screen.contents(), "Привет");
        assert_eq!(screen.cell(0, 0).unwrap().fgcolor(), vt100::Color::Idx(1));
    });
}

#[gpui_kit::test]
async fn terminal_encoding_switch_preserves_previous_text_and_split_output(
    cx: &mut TestAppContext,
) {
    use super::encoding::Encoding;
    let term = focused_terminal(cx, gpui_kit::OperatingSystem::Windows).await;
    for (encoding, text, bytes, expected) in [
        (Encoding::Utf8, "А", "А".as_bytes(), "А"),
        (
            Encoding::Dos866,
            "Привет",
            b"\x8f\xe0\xa8\xa2\xa5\xe2",
            "АПривет",
        ),
        (
            Encoding::ShiftJis,
            "日本",
            b"\x93\xfa\x96\x7b",
            "АПривет日本",
        ),
        (Encoding::Utf8, "Я", "Я".as_bytes(), "АПривет日本Я"),
    ] {
        cx.update(|cx| {
            term.shell.update(cx, |s, cx| {
                s.tab_encoding = Some(encoding);
                s.send(text.as_bytes().to_vec(), cx);
            });
        });
        assert_eq!(term.received.try_recv().unwrap(), bytes);
        for &byte in bytes {
            term._live.try_send(vec![byte]).unwrap();
            cx.run_until_parked();
        }
        cx.update(|cx| assert_eq!(term.shell.read(cx).parser.screen().contents(), expected));
    }
}

#[gpui_kit::test]
async fn hidden_terminal_marks_new_output_and_shows_reconnect_after_loss(cx: &mut TestAppContext) {
    use crate::remote::{Live, channels::terminal_location};
    use std::sync::atomic::{AtomicBool, Ordering};
    let temp = tempfile::tempdir().unwrap();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().join("unavailable"),
    };
    let initial = local.clone();
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(initial, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1400.), px(840.)));
    cx.run_until_parked();
    let (input, _rx) = async_channel::bounded(2);
    let (tx, output) = async_channel::bounded(4);
    let lost = Arc::new(AtomicBool::new(false));
    let shell = cx
        .update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                let first = w.active;
                assert!(
                    w.tab_hint_text(first, cx)
                        .starts_with(&itinavis::label("tabs.local_files"))
                );
                assert!(
                    !w.tab_hint_text(first, cx)
                        .contains(&itinavis::label("tabs.status.folder_failed"))
                );
                let folder = terminal_location().at("/initial".into());
                let live = Live::for_test_connection("fixture", folder.clone(), lost.clone());
                w.create_tab(first, Some(folder), win, cx);
                let id = w.active;
                let scope = w.files[&id].bookmarks.clone();
                let term =
                    w.install_channels(id, live, scope, Some(Loopback { input, output }), win, cx);
                w.create_tab(term, Some(local), win, cx);
                term
            })
        })
        .unwrap();
    cx.run_until_parked();
    let before = crate::transfer::SIGNAL_COUNT.get();
    tx.try_send(b"\x07\x07\x1bg".to_vec()).unwrap();
    cx.run_until_parked();
    assert_eq!(crate::transfer::SIGNAL_COUNT.get(), before + 1);
    cx.update(|cx| {
        let terminal = w.read(cx).files[&shell].shell.as_ref().unwrap().read(cx);
        assert!(!terminal.unread && !terminal.alerts.new_output);
    });
    tx.try_send(b"background update\r\n\x07".to_vec()).unwrap();
    cx.run_until_parked();
    assert_eq!(crate::transfer::SIGNAL_COUNT.get(), before + 2);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            w.read(cx)
                .tab_hint_text(shell, cx)
                .contains(&itinavis::label("tabs.status.unread"))
        );
        assert!(win.try_find(("tab-reconnect", shell)).is_none());
        w.update(cx, |w, cx| w.select_tab(shell, win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(
            w.read(cx)
                .tab_hint_text(shell, cx)
                .contains(&itinavis::label("ssh.status.ready"))
        );
        lost.store(true, Ordering::Relaxed);
        w.update(cx, |_, cx| cx.notify());
        win.render_frame(cx);
        assert!(
            w.read(cx)
                .tab_hint_text(shell, cx)
                .contains(&itinavis::label("tabs.status.connection_lost"))
        );
        assert!(win.find(("tab-reconnect", shell)).visible());
    })
    .unwrap();
}

impl Session for Loopback {
    fn output(&self) -> Receiver<Vec<u8>> {
        self.output.clone()
    }
    fn send(&self, data: Vec<u8>) -> io::Result<()> {
        self.input
            .try_send(data)
            .map_err(|_| io::ErrorKind::WouldBlock.into())
    }
    fn can_send(&self) -> bool {
        !self.input.is_full() && !self.input.is_closed()
    }
    fn emulation(&self) -> Emulation {
        Emulation::default()
    }
    fn exit_code(&self) -> Option<u32> {
        None
    }
    fn resize(&self, _: u16, _: u16) -> io::Result<()> {
        Ok(())
    }
}

struct FocusedTerminal {
    window: gpui_kit::AnyWindowHandle,
    shell: gpui_kit::Entity<Shell>,
    received: Receiver<Vec<u8>>,
    _live: Sender<Vec<u8>>,
    _dir: tempfile::TempDir,
}

async fn focused_terminal(
    cx: &mut TestAppContext,
    os: gpui_kit::OperatingSystem,
) -> FocusedTerminal {
    use gpui_kit::PlatformInfo;
    cx.set_platform_info(PlatformInfo { os, ..MAC });
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    let (input, received) = async_channel::bounded(8);
    let (_live, output) = async_channel::bounded(1);
    let shell = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            workspace.update(cx, |w, cx| {
                let owner = cx.weak_entity();
                assert!(
                    w.tab_hint_text(w.active, cx)
                        .starts_with(&itinavis::label("tabs.local_files"))
                );
                let shell =
                    cx.new(|cx| Shell::new(Loopback { input, output }, "test".into(), owner, cx));
                let slot = w.files.get_mut(&w.active).unwrap();
                slot.terminal_tab = true;
                slot.shell = Some(shell.clone());
                assert!(
                    w.tab_hint_text(w.active, cx)
                        .starts_with(&itinavis::label("tabs.local_terminal"))
                );
                win.focus(&shell.read(cx).focus.clone(), cx);
                cx.notify();
                shell
            })
        })
        .unwrap();
    cx.simulate_window_resize(window, size(px(800.), px(480.)));
    cx.run_until_parked();
    FocusedTerminal {
        window,
        shell,
        received,
        _live,
        _dir: dir,
    }
}

#[gpui_kit::test]
async fn terminal_session_end_keeps_last_row_visible_above_the_reason(cx: &mut TestAppContext) {
    let terminal = focused_terminal(cx, MAC.os).await;
    let rows = cx.update(|cx| terminal.shell.read(cx).parser.screen().size().0);
    terminal
        ._live
        .try_send(format!("\x1b[{rows};1Hlast output").into_bytes())
        .unwrap();
    terminal._live.close();
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update_window(terminal.window, |_, win, cx| win.render_frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(terminal.window, |_, win, cx| {
        let shell = terminal.shell.read(cx);
        assert!(shell.closed);
        assert!(shell.parser.screen().contents().contains("last output"));
        assert_eq!(
            shell.session_end_message(),
            itinavis::label("terminal.end.ssh_channel")
        );
        let footer = win.find("terminal-session-end");
        assert!(footer.visible());
        let viewport = win.find("terminal-final-output").bounds();
        let grid = shell.pointer.grid.get();
        let bottom = grid.origin.y + px(f32::from(rows) * grid.height);
        assert!(
            bottom <= viewport.bottom() + px(1.),
            "{bottom:?} / {viewport:?}"
        );
        assert!(bottom > viewport.top() && bottom <= footer.bounds().top() + px(1.));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn parser_obeys_initial_grid_and_scrollback_after_resize_and_clear(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (_window, owner) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    for limit in [0, 3] {
        let (input, _received) = async_channel::bounded(4);
        let (_tx, output) = async_channel::bounded(4);
        let shell = cx.new(|cx| {
            Shell::with_dimensions(
                Loopback { input, output },
                "test".into(),
                owner.downgrade(),
                super::Dimensions::new(132, 31, limit),
                cx,
            )
        });
        shell.update(cx, |s, cx| {
            assert_eq!(s.parser.screen().size(), (31, 132));
            s.parser.screen_mut().set_size(4, 80);
            for _ in 0..2 {
                s.parser.process(&b"test\r\n".repeat(12));
                s.parser.screen_mut().set_scrollback(usize::MAX);
                assert_eq!(s.parser.screen().scrollback(), limit as usize);
                s.clear_history(cx);
                assert_eq!(s.parser.screen().size(), (4, 80));
                s.parser.screen_mut().set_scrollback(usize::MAX);
                assert_eq!(s.parser.screen().scrollback(), 0);
            }
        });
    }
}

#[gpui_kit::test]
async fn ssh_pair_reuses_each_tab_and_confirms_each_directory_query(cx: &mut TestAppContext) {
    use crate::remote::{Live, channels::terminal_location};
    use gpui_kit::{App, Window, component::WindowExt};
    let temp = tempfile::tempdir().unwrap();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(local, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let (input, received) = async_channel::bounded(8);
    let (tx, output) = async_channel::bounded(8);
    let (files, shell, count) = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            workspace.update(cx, |w, cx| {
                let folder = terminal_location().at("/initial".into());
                let session = Live::for_test_export("user@server:22", folder.clone(), temp.path());
                w.create_tab(w.active, Some(folder), win, cx);
                let files = w.active;
                let scope = w.files[&files].bookmarks.clone();
                let shell = w.install_channels(
                    files,
                    session,
                    scope,
                    Some(Loopback { input, output }),
                    win,
                    cx,
                );
                w.select_tab(shell, win, cx);
                assert_ne!(w.group(files), w.group(shell));
                assert!(w.files[&files].shell.is_none());
                assert!(w.files[&shell].terminal_tab);
                assert_eq!(w.terminal_target(shell, cx), Some(files));
                assert_eq!(w.display_name(shell, cx), "One");
                assert_eq!(w.display_name(files, cx), "One · /initial");
                assert_eq!(w.closing_details(&[shell], cx), "SSH · One");
                assert_eq!(w.closing_details(&[files], cx), "SFTP · One · /initial");
                assert_eq!(
                    w.closing_details(&[files, shell], cx),
                    "SFTP · One · /initial\nSSH · One"
                );
                assert_eq!(w.tab_tooltip(shell, cx), "One\nuser@server:22");
                assert_eq!(w.tab_tooltip(files, cx), "One\nuser@server:22\n/initial");
                for (id, tag) in [(shell, "SSH"), (files, "SFTP")] {
                    let hint = w.tab_hint_text(id, cx);
                    assert!(
                        hint.contains(tag) && hint.contains(&itinavis::label("ssh.status.ready"))
                    );
                }
                (files, shell, w.files.len())
            })
        })
        .unwrap();
    cx.run_until_parked();
    let act = |cx: &mut TestAppContext, action: &dyn Fn(&mut Window, &mut App)| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let check = |cx: &mut TestAppContext, path: &str| {
        cx.update(|cx| {
            let w = workspace.read(cx);
            assert_eq!(w.active, files);
            assert_eq!(w.active_pane(cx).folder().path, std::path::Path::new(path));
            assert_eq!(w.files.len(), count);
        });
        act(cx, &|win, cx| win.press("ctrl-down", cx));
        cx.update(|cx| assert_eq!(workspace.read(cx).active, shell));
    };
    // The combined server button depicts the default horizontal divider.
    act(cx, &|win, cx| {
        let w = workspace.read(cx);
        let sftp = win.find(("pane", w.group(files))).bounds();
        let ssh = win.find(("pane", w.group(shell))).bounds();
        assert_eq!(sftp.left(), ssh.left());
        assert_eq!(sftp.right(), ssh.right());
        assert!(sftp.bottom() <= ssh.top());
    });
    // Right-clicking an inactive terminal must also switch the command target.
    act(cx, &|win, cx| {
        workspace.update(cx, |w, cx| w.select_tab(files, win, cx))
    });
    act(cx, &|win, cx| win.right_click("terminal-screen", cx));
    cx.update(|cx| assert_eq!(workspace.read(cx).active, shell));
    act(cx, &|win, cx| win.press("escape", cx));
    // The panel action is available without a working-directory handshake.
    cx.update(|cx| {
        let workspace = workspace.read(cx);
        let entity = workspace.shell().unwrap();
        let shell = entity.read(cx);
        assert_eq!(shell.appearance.size.pixels(), 17);
        assert_eq!(shell.appearance.font().weight, super::FontWeight(700.));
        assert_eq!(shell.appearance.font().style, super::FontStyle::Italic);
        assert!(shell.appearance.face.strike && shell.appearance.face.underline);
        assert_eq!(shell.log_offer, Some(super::Logging::Raw));
        assert!(shell.recording.is_none());
    });
    assert!(!cx.did_prompt_for_new_path());
    let path = temp.path().join("chosen.log");
    act(cx, &|win, cx| win.click("term-profile-log", cx));
    assert!(!cx.did_prompt_for_new_path());
    act(cx, &|win, cx| win.click("ok", cx));
    assert!(cx.did_prompt_for_new_path());
    // The recorder writes on a dedicated OS thread, outside GPUI's executor.
    cx.background_executor.allow_parking();
    cx.simulate_new_path_selection(|_| Some(path.clone()));
    cx.run_until_parked();
    tx.try_send(b"recorded\r\n".to_vec()).unwrap();
    cx.run_until_parked();
    act(cx, &|win, cx| win.click("term-stop-log", cx));
    tx.try_send(b"after stop".to_vec()).unwrap();
    cx.run_until_parked();
    for _ in 0..100 {
        if std::fs::read(&path).is_ok_and(|bytes| !bytes.is_empty()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(std::fs::read(&path).unwrap(), b"recorded\r\n");
    let original_size = cx
        .update_window(window, |_, win, _| win.viewport_size())
        .unwrap();
    cx.simulate_window_resize(window, size(px(392.), px(540.)));
    act(cx, &|win, cx| {
        assert!(win.try_find(("term-both", shell)).is_none());
        for (id, key) in [
            ("term-files", "terminal.shell.files"),
            ("term-cd", "terminal.shell.cd"),
        ] {
            let button = win.find((id, shell));
            assert_eq!(button.label(), Some(itinavis::label(key).as_str()));
            assert!(button.visible() && button.bounds().size.width < win.rem_size() * 3.);
        }
        workspace.update(cx, |w, cx| {
            w.solo = true;
            cx.notify();
        });
    });
    act(cx, &|win, cx| win.click(("term-both", shell), cx));
    cx.simulate_window_resize(window, original_size);
    cx.update(|cx| assert_eq!(workspace.read(cx).active, files));
    act(cx, &|win, cx| win.press("ctrl-alt-p", cx));
    act(cx, &|win, cx| {
        assert!(win.has_active_dialog(cx));
        win.click("cancel", cx);
    });
    act(cx, &|win, cx| {
        let session = win.find(("file-session", files));
        let button = win.find(("tab-terminal", files));
        assert_eq!(
            button.label(),
            Some(itinavis::label("terminal.layout.linked_ssh").as_str())
        );
        assert!(win.try_find(("term-both", shell)).is_none());
        assert!(session.bounds().bottom() < win.viewport_size().height / 2.);
        assert!(win.find(("ssh-command", files)).visible());
        assert!(session.visible() && button.visible());
        win.click(("tab-terminal", files), cx)
    });
    cx.update(|cx| assert_eq!(workspace.read(cx).active, shell));
    act(cx, &|win, cx| win.press("ctrl-shift-up", cx));
    check(cx, "/initial");
    let shell_input = |cx: &mut TestAppContext| {
        for (shortcut, expected) in [
            ("tab", b"\t".as_slice()),
            ("f2", b"\x1b[H"),
            ("ctrl-a", b"\x01"),
            ("ctrl-c", b"\x03"),
            ("ctrl-d", b"\x04"),
            ("ctrl-f", b"\x06"),
            ("ctrl-l", b"\x0c"),
            ("ctrl-r", b"\x12"),
            ("ctrl-t", b"\x14"),
            ("ctrl-u", b"\x15"),
            ("ctrl-v", b"\x16"),
            ("ctrl-w", b"\x17"),
            ("alt-f", b"\x1bf"),
        ] {
            act(cx, &|win, cx| win.press(shortcut, cx));
            assert_eq!(received.try_recv().as_deref(), Ok(expected), "{shortcut}");
            act(cx, &|win, cx| {
                let w = workspace.read(cx);
                assert_eq!(w.active, shell);
                assert_eq!(w.files.len(), count);
                assert!(w.shell().unwrap().read(cx).focus.is_focused(win));
                assert!(w.tab_popup.is_none());
                assert!(!win.has_active_dialog(cx));
            });
        }
    };
    shell_input(cx);
    act(cx, &|win, cx| {
        assert!(win.try_find(("term-new", shell)).is_none());
        assert!(win.try_find(("term-max", shell)).is_none());
        assert!(
            win.find(("tab-add", workspace.read(cx).group(shell)))
                .visible()
        );
    });
    act(cx, &|win, cx| win.press("ctrl-shift-t", cx));
    act(cx, &|win, cx| {
        assert!(!win.has_active_dialog(cx));
        assert!(win.find(("tabs.new_tab.files", shell)).visible());
        assert!(win.find(("tabs.new_tab.ssh", shell)).visible());
        assert!(win.find(("tabs.new_tab.sftp", shell)).visible());
        win.press("escape", cx);
    });
    act(cx, &|win, cx| win.press("ctrl-shift-enter", cx));
    cx.update(|cx| assert!(workspace.read(cx).expanded));
    act(cx, &|win, _| {
        assert_eq!(win.find(("terminal-caption", shell)).label(), Some("One"))
    });
    shell_input(cx);
    act(cx, &|win, cx| win.press("ctrl-shift-t", cx));
    act(cx, &|win, cx| {
        assert!(win.try_find(("term-new", shell)).is_none());
        assert!(win.try_find(("term-max", shell)).is_none());
        assert!(
            win.try_find(("tab-add", workspace.read(cx).group(shell)))
                .is_none()
        );
        let menu = win.find("popup-menu").bounds();
        assert!(menu.left() >= px(0.) && menu.right() <= win.viewport_size().width);
        assert!(win.find(("tabs.new_tab.ssh", shell)).visible());
        win.press("escape", cx);
    });
    shell_input(cx);
    act(cx, &|win, cx| win.press("ctrl-shift-enter", cx));
    cx.update(|cx| assert!(!workspace.read(cx).expanded));
    let host = cx.update(|cx| cx.platform_info());
    cx.set_platform_info(MAC);
    act(cx, &|win, cx| win.press("cmd-shift-enter", cx));
    cx.update(|cx| assert!(workspace.read(cx).expanded));
    shell_input(cx);
    act(cx, &|win, cx| win.press("cmd-shift-enter", cx));
    cx.update(|cx| assert!(!workspace.read(cx).expanded));
    cx.set_platform_info(host);
    assert!(received.is_empty());
    tx.try_send(b"\x1b]7;file://server/initial/two%20words\x07".to_vec())
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).tab_tooltip(shell, cx),
            "One\nuser@server:22\n/initial/two words"
        )
    });
    tx.try_send(b"\x1b]7;file://server/initial/child\x07".to_vec())
        .unwrap();
    cx.run_until_parked();
    act(cx, &|win, cx| win.click(("term-files", shell), cx));
    check(cx, "/initial/child");
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.display_name(files, cx), "One · /initial/child");
        assert!(w.notice.is_none(), "the file pane already shows the path");
        assert!(w.tab_tooltip(files, cx).ends_with("/initial/child"));
    });
    assert!(received.is_empty());
    act(cx, &|win, cx| win.click(("term-cd", shell), cx));
    assert!(received.is_empty());
    act(cx, &|win, cx| win.click("ok", cx));
    assert_eq!(received.try_recv().unwrap(), b"cd '/initial/child'\r");
    cx.update(|cx| {
        assert_eq!(
            workspace.read(cx).tab_tooltip(shell, cx),
            "One\nuser@server:22"
        )
    });

    // The reverse direction is explicit, never a side effect of focusing
    // files or the terminal. It must reuse this tab's shell.
    for action in ["cancel", "ok"] {
        act(cx, &|win, cx| win.press("ctrl-shift-up", cx));
        act(cx, &|win, cx| win.click(("tab-cd", files), cx));
        assert!(received.is_empty());
        act(cx, &|win, cx| {
            assert!(win.has_active_dialog(cx));
            assert_eq!(workspace.read(cx).active, shell);
            assert_eq!(workspace.read(cx).files.len(), count);
            win.click(action, cx);
        });
        if action == "ok" {
            assert_eq!(received.try_recv().unwrap(), b"cd '/initial/child'\r");
        }
        assert!(received.is_empty());
    }

    for path in ["/tmp/one", "/tmp/one/deeper;name"] {
        act(cx, &|win, cx| win.press("enter", cx));
        assert_eq!(received.try_recv().unwrap(), b"\r");
        act(cx, &|win, cx| win.click(("term-files", shell), cx));
        assert!(received.is_empty());
        act(cx, &|win, cx| win.click("ok", cx));
        let query = String::from_utf8(received.try_recv().unwrap()).unwrap();
        let token = query
            .split_once("777;")
            .unwrap()
            .1
            .split_once("%s")
            .unwrap()
            .0;
        assert!(query.ends_with("\"$PWD\"\r"));
        tx.try_send(format!("\x1b]777;{token}{path}\x07").into_bytes())
            .unwrap();
        cx.run_until_parked();
        check(cx, path);
    }

    // Cancel and timeout must retain the working directory and unlock the button.
    act(cx, &|win, cx| win.press("enter", cx));
    assert_eq!(received.try_recv().unwrap(), b"\r");
    cx.set_platform_info(MAC);
    act(cx, &|win, cx| win.press("cmd-shift-f", cx));
    act(cx, &|win, cx| win.click("cancel", cx));
    cx.set_platform_info(host);
    assert!(received.is_empty());
    let files_here = if host.is_mac() {
        "cmd-shift-f"
    } else {
        "ctrl-shift-h"
    };
    act(cx, &|win, cx| win.press(files_here, cx));
    act(cx, &|win, cx| win.click("cancel", cx));
    assert!(received.is_empty());
    act(cx, &|win, cx| win.press(files_here, cx));
    act(cx, &|win, cx| win.click("ok", cx));
    assert!(received.try_recv().is_ok());
    cx.background_executor
        .advance_clock(std::time::Duration::from_secs(6));
    cx.run_until_parked();
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert_eq!(w.active, shell);
        assert!(!w.shell().unwrap().read(cx).loading_files);
    });
    act(cx, &|win, cx| win.press("ctrl-shift-up", cx));
    check(cx, "/tmp/one/deeper;name");
    // The file line prepares text in its paired shell, without sending to
    // the local machine, typing commands or changing directory implicitly.
    act(cx, &|win, cx| win.press("ctrl-shift-up", cx));
    act(cx, &|win, cx| {
        win.click(("ssh-command", files), cx);
        win.input("echo hi", cx);
        win.press("enter", cx);
    });
    assert!(received.is_empty());
    act(cx, &|win, cx| {
        assert_eq!(workspace.read(cx).active, shell);
        assert!(win.find("terminal-command").visible());
        win.press("enter", cx);
    });
    assert_eq!(received.try_recv().unwrap(), b"echo hi\r");
    act(cx, &|win, cx| {
        workspace.update(cx, |w, cx| w.close_tab(files, win, cx))
    });
    cx.update(|cx| {
        let w = workspace.read(cx);
        assert!(!w.files.contains_key(&files));
        assert!(w.files[&shell].shell.as_ref().unwrap().read(cx).running());
        assert_eq!(w.terminal_target(shell, cx), None);
    });

    // The drop must transfer the session and its history, including output no longer on screen.
    let (terminal, connection) = cx.update(|cx| {
        let slot = &workspace.read(cx).files[&shell];
        (slot.shell.clone().unwrap(), slot.session.clone().unwrap())
    });
    tx.try_send(format!("earlier output\r\n{}", "line\r\n".repeat(90)).into_bytes())
        .unwrap();
    cx.run_until_parked();
    act(cx, &|win, cx| {
        let tab = win.find(("tab", shell)).bounds();
        win.drag(tab.center(), gpui_kit::point(px(-115.), px(140.)), cx);
    });
    tx.try_send(b"after transfer\r\n".to_vec()).unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(!workspace.read(cx).files.contains_key(&shell));
        let next = Workspace::workspaces(cx).find(|w| w != &workspace).unwrap();
        let next = next.read(cx);
        let moved = &next.files[&next.active];
        assert_eq!(moved.shell.as_ref(), Some(&terminal));
        assert!(Arc::ptr_eq(moved.session.as_ref().unwrap(), &connection));
        terminal.update(cx, |s, _| {
            assert!(s.running());
            assert!(!s.parser.screen().contents().contains("earlier output"));
            let history =
                itinavis_terminal::history::History::capture(s.parser.screen_mut()).text();
            assert!(history.contains("earlier output") && history.contains("after transfer"));
        });
    });
}

#[gpui_kit::test]
async fn files_and_terminals_share_one_active_tab_line_even_with_compact_headers(
    cx: &mut TestAppContext,
) {
    use gpui_kit::component::ActiveTheme;
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1780.), px(790.)));
    let (input, _received) = async_channel::bounded(2);
    let (_keep_open, output) = async_channel::bounded(2);
    let ids = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            workspace.update(cx, |w, cx| {
                let mut ids = vec![w.active];
                for _ in 0..2 {
                    let session = Loopback {
                        input: input.clone(),
                        output: output.clone(),
                    };
                    let owner = cx.weak_entity();
                    let shell = cx.new(|cx| Shell::new(session, "bash".into(), owner, cx));
                    w.add_terminal_tab(w.active, shell, Some(crate::SplitAxis::Columns), win, cx);
                    ids.push(w.active);
                }
                assert_eq!(w.display_name(ids[1], cx), "bash");
                assert_eq!(w.display_name(ids[2], cx), "bash (1)");
                w.files.get_mut(&ids[2]).unwrap().title = Some("custom".into());
                assert_eq!(w.display_name(ids[2], cx), "custom");
                ids
            })
        })
        .unwrap();
    cx.run_until_parked();
    for (show, bottom) in [(true, false), (true, true), (false, true), (false, false)] {
        for &id in &ids {
            cx.update_window(window, |_, win, cx| {
                workspace.update(cx, |w, cx| {
                    w.settings.show_tabs = show;
                    w.settings.tab_bar.hide_single = false;
                    w.settings.tab_bar.bottom = bottom;
                    w.select_tab(id, win, cx);
                });
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                let w = workspace.read(cx);
                let scale = win.scale_factor();
                let header = if show { "tab" } else { "tab-hidden" };
                let headers = ids
                    .iter()
                    .map(|&id| win.find((header, id)).bounds().scale(scale))
                    .collect::<Vec<_>>();
                let active = win.find((header, id)).bounds().scale(scale);
                let quads = win.painted_quads();
                let lines = quads
                    .iter()
                    .filter(|q| {
                        q.background.as_solid() == Some(cx.theme().primary)
                            && q.content_mask.bounds.contains(&q.bounds.center())
                            && q.bounds.size.height.as_f32() == 2. * scale
                            && q.bounds.size.width.as_f32() > 10. * scale
                            && headers.iter().any(|h| h.contains(&q.bounds.center()))
                    })
                    .map(|q| q.bounds)
                    .collect::<Vec<_>>();
                assert_eq!(lines.len(), 1, "{show} {bottom} {active:?} {lines:?}");
                let line = lines[0].center();
                assert!(active.contains(&line));
                assert_eq!(line.y > active.center().y, bottom);
                if let Some(shell) = w.shell() {
                    assert!(shell.read(cx).focus.is_focused(win));
                    win.click("terminal-command", cx);
                    win.render_frame(cx);
                    assert!(
                        !workspace
                            .read(cx)
                            .shell()
                            .unwrap()
                            .read(cx)
                            .focus
                            .is_focused(win)
                    );
                    assert_eq!(workspace.read(cx).active, id);
                }
            })
            .unwrap();
            cx.run_until_parked();
        }
    }
}

#[gpui_kit::test]
async fn folder_reports_reuse_the_original_files_tab_and_never_type_commands(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let child = temp.path().join("Папка +#%");
    std::fs::create_dir(&child).unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let (input, received) = async_channel::bounded(4);
    let (tx, output) = async_channel::bounded(4);
    let (id, original, shell) = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            w.update(cx, |w, cx| {
                let original = w.active;
                let files = w.files[&original].pane.entity_id();
                let owner = cx.weak_entity();
                let shell = cx.new(|cx| {
                    let mut s = Shell::new(Loopback { input, output }, "test".into(), owner, cx);
                    s.linked_files = Some(files);
                    s.file_axis = crate::SplitAxis::Columns;
                    s.parser.callbacks_mut().local = true;
                    s
                });
                w.add_terminal_tab(original, shell.clone(), None, win, cx);
                (w.active, original, shell)
            })
        })
        .unwrap();
    let count = cx.update(|cx| w.read(cx).files.len());
    let report = |path: &std::path::Path, cx: &mut TestAppContext| {
        tx.try_send(format!("\x1b]9;9;{}\x07", path.display()).into_bytes())
            .unwrap();
        cx.run_until_parked();
    };
    report(&child, cx);
    // Windows can switch away before the terminal receives Tab and restore
    // the Alt snapshot before the activation notification.
    let set_alt = |cx: &mut TestAppContext, alt| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.dispatch_event(
                gpui_kit::PlatformInput::ModifiersChanged(gpui_kit::ModifiersChangedEvent {
                    modifiers: gpui_kit::Modifiers {
                        alt,
                        ..Default::default()
                    },
                    capslock: gpui_kit::Capslock { on: false },
                }),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
    };
    set_alt(cx, true);
    gpui_kit::VisualTestContext::from_window(window, cx).deactivate_window();
    set_alt(cx, true);
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    set_alt(cx, false);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.is_window_active());
        assert!(shell.read(cx).focus.is_focused(win));
        assert!(received.is_empty());
        assert_eq!(
            w.read(cx).files[&original].pane.read(cx).folder().path,
            temp.path()
        );
        win.press("tab", cx);
        assert_eq!(received.try_recv().unwrap(), b"\t");
        win.press("ctrl-c", cx);
        assert_eq!(received.try_recv().unwrap(), b"\x03");
        assert!(shell.read(cx).focus.is_focused(win));
        win.press(
            if cx.platform_info().is_mac() {
                "cmd-shift-f"
            } else {
                "ctrl-shift-h"
            },
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update_window(window, |_, win, cx| {
            w.update(cx, |w, cx| {
                assert_eq!(w.active, original);
                assert_eq!(w.active_pane(cx).folder().path, child);
                assert_eq!(w.files.len(), count);
                w.select_tab(id, win, cx);
                w.show_files_and_terminal(id, win, cx);
                assert_ne!(w.group(original), w.group(id));
                assert_eq!(w.files.len(), count);
            });
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update(|cx| shell.update(cx, |s, _| s.auto_files = true));
    report(temp.path(), cx);
    cx.update(|cx| {
        let w = w.read(cx);
        assert_eq!(w.active, original);
        assert_eq!(w.active_pane(cx).folder().path, temp.path());
        assert!(received.is_empty());
    });
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| w.select_tab(id, win, cx));
        win.render_frame(cx);
        win.press("ctrl-shift-l", cx);
    })
    .unwrap();
    cx.run_until_parked();
    for button in ["startup.mode.files", "navigation.mode.tree", "ok"] {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click(button, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update(|cx| {
        let w = w.read(cx);
        assert_eq!(w.active, original);
        assert_eq!(w.files.len(), count);
        assert_eq!(
            w.active_pane(cx).navigation(),
            itinavis_files_ui::Navigation::Tree
        );
        assert!(received.is_empty());
    });
}

#[gpui_kit::test]
async fn block_shortcut_and_hex_view_never_send_input(cx: &mut TestAppContext) {
    cx.set_platform_info(MAC);
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(folder, true, win, cx))
            })
        })
        .await
        .unwrap();
    let (input, received) = async_channel::bounded(2);
    let (incoming, output) = async_channel::bounded(1);
    let shell = cx
        .update_window(window, |_, win, cx| {
            win.activate_window();
            workspace.update(cx, |w, cx| {
                let owner = cx.weak_entity();
                let shell =
                    cx.new(|cx| Shell::new(Loopback { input, output }, "test".into(), owner, cx));
                let slot = w.files.get_mut(&w.active).unwrap();
                slot.terminal_tab = true;
                slot.shell = Some(shell.clone());
                w.focus_command(win, cx);
                cx.notify();
                shell
            })
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        shell.update(cx, |shell, cx| {
            shell.parser.process("a界xQ\r\nbB".as_bytes());
            shell.pointer.selected = Some(super::Selection::new((0, 1), (1, 3), false));
            win.focus(&shell.focus, cx);
        });
        for (key, expected) in [
            ("ctrl-shift-b", "界x\nB  "),
            ("ctrl-shift-c", "界xQ\nbB"),
            ("cmd-shift-b", "界x\nB  "),
            ("cmd-c", "界xQ\nbB"),
        ] {
            win.press(key, cx);
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some(expected),
                "{key}"
            );
        }
        win.press("cmd-r", cx);
        assert!(received.is_empty());
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("hello".into()));
        win.press("cmd-v", cx);
        assert_eq!(received.try_recv().unwrap(), b"hello");
        shell.update(cx, |s, cx| s.confirm_hex(win, cx));
        assert!(shell.read(cx).hex.is_none());
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("ok", cx);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    incoming.try_send(vec![b'A'; 300]).unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(shell.read(cx).hex.is_some());
        assert!(win.find("hex-pause").visible());
        win.click("terminal.hex.previous", cx);
        win.render_frame(cx);
        win.click("hex-clear", cx);
        win.render_frame(cx);
        win.press("escape", cx);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(shell.read(cx).hex.is_none());
        assert!(received.is_empty());
    });
    incoming.try_send(b"\r\nexample\r\n".to_vec()).unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.focus(&shell.read(cx).focus.clone(), cx);
        win.press("cmd-f", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.click("search-query", cx);
        win.input("example", cx);
    })
    .unwrap();
    // Let the query subscription update the bar before testing its suffix.
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("search-clear").visible());
        let bar = shell.read(cx).search.bar.as_ref().unwrap().read(cx);
        assert_eq!(bar.hits().len(), 1);
        win.click("search-clear", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.try_find("search-clear").is_none());
        let bar = shell.read(cx).search.bar.as_ref().unwrap().read(cx);
        assert!(bar.hits().is_empty());
        assert!(received.is_empty());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn local_picker_and_session_dispatch_are_reachable(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt;
    let path = crate::settings::config_file("terminal-commands.json").unwrap();
    std::fs::write(path, r#"{"Tools/Echo":"echo 1"}"#).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_path_buf(),
    };
    let mut settings = Settings::read();
    settings.startup.dual = true;
    settings.configured = true;
    settings.save().unwrap();
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1080.), px(760.)));
    cx.update_window(window, |_, win, _| win.activate_window())
        .unwrap();
    cx.run_until_parked();
    let keys = |cx: &mut TestAppContext, keys: &[&str]| {
        for &key in keys {
            cx.update_window(window, |_, win, cx| {
                win.render_frame(cx);
                if let Some(text) = key.strip_prefix('=') {
                    win.input(text, cx);
                } else if let Some(button) = key.strip_prefix('#') {
                    win.click(button.to_owned(), cx);
                } else {
                    win.press(key, cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
        }
    };
    keys(cx, &["ctrl-alt-p"]);
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(win.find("terminal.local.program").visible());
        assert!(win.find("terminal.emulation").visible());
    })
    .unwrap();
    keys(cx, &["escape"]);
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    let (first, rx_a) = async_channel::bounded(2);
    let (second, rx_b) = async_channel::bounded(1);
    let (_keep_open, output) = async_channel::bounded(1);
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            for (id, input) in [first, second.clone()].into_iter().enumerate() {
                let session = Loopback {
                    input,
                    output: output.clone(),
                };
                let owner = cx.weak_entity();
                let shell = cx.new(|cx| Shell::new(session, format!("test-{id}"), owner, cx));
                let slot = w.files.get_mut(&id).unwrap();
                slot.shell = Some(shell);
                slot.terminal_tab = true;
            }
            w.focus_command(win, cx);
            cx.notify();
        })
    })
    .unwrap();
    cx.run_until_parked();
    keys(cx, &["ctrl-shift-m", "#all", "#direct"]);
    cx.update_window(window, |_, win, cx| {
        assert!(!win.has_active_dialog(cx));
        assert!(rx_a.is_empty() && rx_b.is_empty());
    })
    .unwrap();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    keys(cx, &["cmd-c", "cmd-v", "cmd-r"]);
    assert!(rx_a.is_empty() && rx_b.is_empty());
    for (shortcut, expected) in [("tab", b"\t"), ("ctrl-c", b"\x03")] {
        keys(cx, &[shortcut]);
        assert_eq!(rx_a.try_recv().unwrap(), expected);
        assert_eq!(rx_b.try_recv().unwrap(), expected);
    }
    keys(cx, &["#direct"]);
    keys(cx, &["#commands-library", "#saved-command-Tools/Echo"]);
    // Even with all recipients checked, the toolbar targets the active terminal only.
    keys(cx, &["#snippet.send"]);
    assert_eq!(rx_a.try_recv().unwrap(), b"echo 1\r");
    assert!(rx_b.is_empty());
    second.try_send(vec![]).unwrap();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        win.right_click("saved-command-Tools/Echo", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let mut menu = win.within("popup-menu");
        let insert = menu.find_by_label(&itinavis::label("snippet.insert"));
        menu.click(insert.path().last().unwrap().clone(), cx);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    assert!(rx_a.is_empty(), "inserting a draft must not send it");
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        let draft = w.read(cx).shell().unwrap().read(cx).draft.clone().unwrap();
        draft.update(cx, |input, cx| input.focus(win, cx));
    })
    .unwrap();
    cx.run_until_parked();
    keys(cx, &["ctrl-enter", "=echo 2", "enter"]);
    cx.update(|cx| {
        let draft = w.read(cx).shell().unwrap().read(cx).draft.clone().unwrap();
        assert_eq!(draft.read(cx).value().as_str(), "echo 1\necho 2");
    });
    assert!(rx_a.is_empty(), "no partial delivery if one queue is full");
    assert_eq!(rx_b.try_recv().unwrap(), Vec::<u8>::new());
    keys(cx, &["enter"]);
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    assert_eq!(rx_a.try_recv().unwrap(), b"echo 1\recho 2\r");
    assert_eq!(rx_b.try_recv().unwrap(), b"echo 1\recho 2\r");
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| w.focus_command(win, cx));
    })
    .unwrap();
    keys(
        cx,
        &[
            "ctrl-alt-k",
            "#guard-password",
            "=temporary",
            "#guard-repeat",
            "=temporary",
            "#ok",
        ],
    );
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            assert!(w.locked(w.active, cx));
            let count = w.files.len();
            assert!(!w.request_exit(win, cx));
            w.close_tab(w.active, win, cx);
            assert_eq!(w.files.len(), count);
            assert!(w.shell().unwrap().read(cx).draft.is_none());
            w.shell()
                .unwrap()
                .update(cx, |s, cx| s.send(b"no".to_vec(), cx));
            assert!(rx_a.is_empty() && rx_b.is_empty());
        });
    })
    .unwrap();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    keys(cx, &["ctrl-alt-k", "#guard-password", "=temporary", "#ok"]);
    cx.update(|cx| assert!(!w.read(cx).locked(w.read(cx).active, cx)));
}

#[gpui_kit::test]
async fn shared_command_bar_sends_without_dialog_and_resumes_only_in_the_field(
    cx: &mut TestAppContext,
) {
    use gpui_kit::component::WindowExt;
    use std::time::Duration;
    cx.set_platform_info(MAC);
    let temp = tempfile::tempdir().unwrap();
    let folder = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let mut settings = Settings::read();
    settings.startup.dual = true;
    settings.command = true;
    settings.configured = true;
    settings.save().unwrap();
    let (window, workspace) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::new(folder, win, cx))
            })
        })
        .await
        .unwrap();
    cx.simulate_window_resize(window, size(px(1080.), px(760.)));
    let (first, rx_a) = async_channel::bounded(8);
    let (second, rx_b) = async_channel::bounded(8);
    let (_keep_open, output) = async_channel::bounded(1);
    cx.update_window(window, |_, win, cx| {
        win.activate_window();
        workspace.update(cx, |w, cx| {
            w.create_tab(1, None, win, cx);
            for (id, input) in [(1, first), (w.active, second)] {
                let session = Loopback {
                    input,
                    output: output.clone(),
                };
                let owner = cx.weak_entity();
                let shell = cx.new(|cx| Shell::new(session, format!("test-{id}"), owner, cx));
                let slot = w.files.get_mut(&id).unwrap();
                slot.shell = Some(shell);
                slot.terminal_tab = true;
            }
            w.select_tab(0, win, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    let act = |cx: &mut TestAppContext,
               action: &dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            action(win, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    // The command strip stays above the enabled toolbar even when expanded.
    let mut baseline = None;
    for (id, expanded, buttons) in [
        (0, false, true),
        (1, false, true),
        (1, true, true),
        (1, true, false),
        (0, false, true),
    ] {
        cx.update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                w.select_tab(id, win, cx);
                w.expanded = expanded;
                w.settings.buttons = buttons;
                cx.notify();
            });
            win.render_frame(cx);
            let bounds = win.find("command-footer").bounds();
            if buttons {
                assert_eq!(bounds.bottom(), win.find("function-keys").bounds().top());
            } else {
                assert!(win.try_find("function-keys").is_none());
                assert_eq!(bounds.bottom(), win.viewport_size().height);
            }
            if expanded {
                assert_eq!(bounds.left(), gpui_kit::px(0.));
            } else {
                assert_eq!(bounds.left(), win.find("workspace-rail").bounds().right());
                assert_eq!(*baseline.get_or_insert(bounds), bounds);
            }
        })
        .unwrap();
        cx.run_until_parked();
    }
    act(cx, &|win, cx| {
        win.click(("local-command", 0usize), cx);
        win.input("local draft", cx);
        win.press("cmd-shift-m", cx);
    });
    act(cx, &|win, cx| {
        assert!(!win.has_active_dialog(cx));
        assert!(win.try_find(("local-command", 0usize)).is_none());
        let popup = win.find("command-recipients").bounds();
        assert!(popup.bottom() <= win.find("command-footer").bounds().top());
        win.click(("group", 1usize), cx);
        win.render_frame(cx);
        win.click("send-series", cx);
        win.press("escape", cx);
        win.click("terminal-command", cx);
        win.input("echo hi", cx);
        win.press("enter", cx);
    });
    act(cx, &|win, cx| {
        assert!(!win.has_active_dialog(cx));
    });
    assert_eq!(rx_a.try_recv().unwrap(), b"echo hi\r");
    // Pressing a shortcut or invoking the menu directly must not replace the
    // recipients (or the entire bar) while the second packet is pending.
    for key in ["ctrl-shift-m", "cmd-shift-m", "escape"] {
        act(cx, &|win, cx| {
            win.press(key, cx);
            assert!(win.try_find("all").is_none());
            assert!(win.find("command-audience").visible());
        });
    }
    act(cx, &|win, cx| {
        workspace.update(cx, |w, cx| {
            assert!(w.sending_commands(cx));
            w.send_dialog(win, cx);
            w.focus_command(win, cx);
            assert!(w.sending_commands(cx));
        });
        win.render_frame(cx);
        assert!(win.try_find("all").is_none());
        assert!(win.find("command-audience").visible());
    });
    cx.background_executor
        .advance_clock(Duration::from_millis(149));
    cx.run_until_parked();
    assert!(rx_b.is_empty());
    cx.background_executor
        .advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(rx_b.try_recv().unwrap(), b"echo hi\r");
    act(cx, &|win, cx| win.click("command-close", cx));
    act(cx, &|win, cx| {
        assert_eq!(
            win.find(workspace.read(cx).command_input_id(0usize))
                .value(),
            Some("local draft")
        );
        workspace.update(cx, |w, cx| w.select_tab(1, win, cx));
    });
    act(cx, &|win, cx| {
        assert!(win.try_find(("local-command", 0usize)).is_none());
        assert!(win.find("terminal-command").visible());
        win.press("x", cx);
    });
    assert_eq!(rx_a.try_recv().unwrap(), b"x");
    assert!(rx_b.is_empty());
    act(cx, &|win, cx| win.click("command-targets", cx));
    act(cx, &|win, cx| {
        let popup = win.find("command-recipients").bounds();
        let x = win.mouse_position().x;
        assert!(
            (popup.left() - x).abs() <= win.rem_size(),
            "{popup:?} {x:?}"
        );
        win.click(("destination", 2usize), cx);
        win.click(("destination", 1usize), cx);
        win.click("direct", cx);
    });
    act(cx, &|win, cx| {
        assert!(!win.has_active_dialog(cx));
        assert!(win.find("command-live").visible());
        assert!(win.find("command-caret").visible());
        win.press("z", cx);
    });
    assert_eq!(rx_a.try_recv().unwrap(), b"z");
    assert_eq!(rx_b.try_recv().unwrap(), b"z");
    act(cx, &|win, cx| {
        assert!(win.try_find("command-live-text").is_none());
        win.click("terminal-screen", cx);
    });
    act(cx, &|win, cx| {
        assert!(win.try_find("command-caret").is_none());
        win.press("f", cx);
    });
    assert_eq!(rx_a.try_recv().unwrap(), b"f");
    assert!(rx_b.is_empty(), "ordinary PTY input must never broadcast");

    act(cx, &|win, cx| win.click(("tab", 2usize), cx));
    act(cx, &|win, cx| {
        win.press("k", cx);
        win.click("command-live", cx);
    });
    assert!(rx_a.is_empty());
    assert_eq!(rx_b.try_recv().unwrap(), b"k");
    act(cx, &|win, cx| {
        assert!(win.find("command-caret").visible());
        win.press("a", cx);
        win.press("escape", cx);
    });
    assert_eq!(rx_a.try_recv().unwrap(), b"a");
    assert_eq!(rx_b.try_recv().unwrap(), b"a");

    // A real tab change can unmount the bar. It must cancel the remainder
    // explicitly, including packets whose timers are already scheduled.
    act(cx, &|win, cx| {
        assert!(workspace.read(cx).settings.stagger_commands);
        win.click("terminal-command", cx);
        win.input("pwd", cx);
        win.press("enter", cx);
    });
    assert_eq!(rx_a.try_recv().unwrap(), b"pwd\r");
    act(cx, &|win, cx| {
        workspace.update(cx, |w, cx| w.select_tab(0, win, cx));
        win.render_frame(cx);
        let w = workspace.read(cx);
        assert_eq!(
            w.notice,
            Some(itinavis::label_in(
                "command.dispatch.series_cancel",
                w.settings.language
            ))
        );
    });
    cx.background_executor
        .advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    assert!(rx_b.is_empty());
}

#[gpui_kit::test]
async fn named_server_tabs_keep_distinct_numbers_and_per_tab_aliases(cx: &mut TestAppContext) {
    use crate::remote::{Live, channels::terminal_location};
    let temp = tempfile::tempdir().unwrap();
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let (window, w) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
            bind_keys(cx);
            gpui_kit::open_window(Default::default(), cx, move |win, cx| {
                cx.new(|cx| Workspace::open_workspace(local, true, win, cx))
            })
        })
        .await
        .unwrap();
    cx.run_until_parked();
    let mut channels = Vec::new();
    let mut ids = Vec::new();
    for host in ["one", "two"] {
        let (input, rx) = async_channel::bounded(2);
        let (tx, output) = async_channel::bounded(2);
        channels.push((rx, tx));
        let pair = cx
            .update_window(window, |_, win, cx| {
                w.update(cx, |w, cx| {
                    w.settings.show_tabs = true;
                    w.settings.tab_bar.hide_single = false;
                    let folder = terminal_location().at("/srv/данные".into());
                    let mut live = Live::for_test(&format!("alex@{host}:22"), folder.clone());
                    Arc::get_mut(&mut live).unwrap().name = "develop".into();
                    w.create_tab(0, Some(folder), win, cx);
                    let file = w.active;
                    let scope = w.files[&file].bookmarks.clone();
                    let tty = w.install_channels(
                        file,
                        live,
                        scope,
                        Some(Loopback { input, output }),
                        win,
                        cx,
                    );
                    w.select_tab(tty, win, cx);
                    (file, tty)
                })
            })
            .unwrap();
        cx.run_until_parked();
        ids.push(pair);
    }
    let ((file1, tty1), (file2, tty2)) = (ids[0], ids[1]);
    cx.update(|cx| {
        let w = w.read(cx);
        assert_eq!(w.display_name(tty1, cx), "develop");
        assert_eq!(w.display_name(tty2, cx), "develop 02");
        assert_eq!(w.display_name(file1, cx), "develop · /srv/данные");
        assert_eq!(w.display_name(file2, cx), "develop 02 · /srv/данные");
        assert!(
            w.tab_tooltip(file2, cx)
                .ends_with("alex@two:22\n/srv/данные")
        );
    });
    let rename = |cx: &mut TestAppContext, value: &str, accept: bool| {
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert!(win.find(("tab", tty2)).visible());
            win.right_click(("tab", tty2), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            let mut menu = win.within("popup-menu");
            let action = menu.find_by_label(&itinavis::label("tabs.title"));
            menu.click(action.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            win.click("tab-name", cx);
            win.press(crate::tests::SELECT_ALL_TEXT, cx);
            if value.is_empty() {
                win.press("backspace", cx);
            } else {
                win.input(value, cx);
            }
            win.click(if accept { "ok" } else { "cancel" }, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    rename(cx, "logs", true);
    rename(cx, "discarded", false);
    cx.update(|cx| {
        let w = w.read(cx);
        assert_eq!(w.display_name(tty2, cx), "logs");
        assert_eq!(w.tab_tooltip(tty2, cx), "logs\ndevelop\nalex@two:22");
        assert_eq!(w.display_name(file2, cx), "develop 02 · /srv/данные");
        assert_eq!(w.files[&tty2].session.as_ref().unwrap().name, "develop");
    });
    rename(cx, "", true);
    cx.update(|cx| assert_eq!(w.read(cx).display_name(tty2, cx), "develop 02"));
    cx.update_window(window, |_, win, cx| {
        w.update(cx, |w, cx| {
            w.create_tab(file1, None, win, cx);
            assert_eq!(w.display_name(w.active, cx), "develop 03 · /srv/данные");
            w.create_tab(0, Some(terminal_location().at("/".into())), win, cx);
            let id = w.active;
            let mut session = Live::for_test("alex@three:22", terminal_location());
            Arc::get_mut(&mut session).unwrap().name = "Production / Europe".into();
            w.files.get_mut(&id).unwrap().session = Some(session);
            w.number_connection_tab(id);
            assert_eq!(w.display_name(id, cx), "Production / Europe · /");
            assert!(w.tab_tooltip(id, cx).ends_with("\n/"));
        })
    })
    .unwrap();
}
