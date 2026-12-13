use super::{Emulation, Session, Shell};
use crate::{Settings, Workspace, bind_keys};
use async_channel::{Receiver, Sender};
use gpui_kit::{AppContext, TestAppContext, px, size, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use std::{io, sync::Arc};

struct Loopback {
    input: Sender<Vec<u8>>,
    output: Receiver<Vec<u8>>,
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

#[gpui_kit::test]
async fn block_shortcut_and_hex_view_never_send_input(cx: &mut TestAppContext) {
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
        win.press("ctrl-shift-b", cx);
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("界x\nB  ")
        );
        win.press("ctrl-shift-c", cx);
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("界xQ\nbB")
        );
        assert!(received.is_empty());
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
        win.click("terminal_hex_previous", cx);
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
}

#[gpui_kit::test]
async fn local_picker_and_session_dispatch_are_reachable(cx: &mut TestAppContext) {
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
        assert!(win.find("local_program").visible());
        assert!(win.find("terminal_emulation").visible());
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
    second.try_send(vec![]).unwrap();
    let path = crate::settings::config_file("terminal-commands.json").unwrap();
    std::fs::write(path, r#"{"Tools/Echo":"echo 1"}"#).unwrap();
    keys(
        cx,
        &[
            "ctrl-shift-m",
            "#all",
            "#commands-library",
            "#saved-command-0",
            "#snippet_insert",
        ],
    );
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    assert!(rx_a.is_empty(), "the library can only populate the draft");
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
