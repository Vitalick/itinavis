use super::{
    ConnectionEvent, ConnectionLog, Incident, MAX_LOGS, SessionEnd, file_name, fs, recent, report,
};
use crate::{Shell, Workspace, bind_keys, menus::Item};
use gpui_kit::{AppContext, TestAppContext, component::WindowExt, test::TestWindowExt};
use itinavis_files::{LocalFiles, Location};
use itinavis_terminal::{Emulation, Session};
use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

struct TestSession {
    log: Arc<Mutex<ConnectionLog>>,
    reader: async_channel::Receiver<Vec<u8>>,
    end: SessionEnd,
}

impl Session for TestSession {
    fn output(&self) -> async_channel::Receiver<Vec<u8>> {
        self.reader.clone()
    }
    fn send(&self, _: Vec<u8>) -> io::Result<()> {
        panic!("unexpected send")
    }
    fn resize(&self, _: u16, _: u16) -> io::Result<()> {
        Ok(())
    }
    fn can_send(&self) -> bool {
        true
    }
    fn emulation(&self) -> Emulation {
        Emulation::default()
    }
    fn connection_log(&self) -> Option<ConnectionLog> {
        Some(self.log.lock().unwrap().clone())
    }
    fn end_reason(&self) -> Option<&SessionEnd> {
        Some(&self.end)
    }
}

#[gpui_kit::test]
async fn waiting_recovery_and_diagnostic_report_without_recording(cx: &mut TestAppContext) {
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
            Workspace::workspace_window(folder.clone(), cx)
        })
        .await
        .unwrap();
    let log = Arc::new(Mutex::new(ConnectionLog::default()));
    let (tx, reader) = async_channel::unbounded();
    let session = TestSession {
        log: log.clone(),
        reader,
        end: SessionEnd::Network {
            message: "private-name@127.0.0.1 /secret".into(),
            code: Some(10054),
        },
    };
    let shell = cx
        .update_window(window, |_, win, cx| {
            workspace.update(cx, |w, cx| {
                let owner = cx.weak_entity();
                let shell = cx.new(|cx| Shell::new(session, "private-name".into(), owner, cx));
                let slot = w.files.get_mut(&w.active).unwrap();
                slot.terminal_tab = true;
                slot.shell = Some(shell.clone());
                win.focus(&shell.read(cx).focus.clone(), cx);
                cx.notify();
                shell
            })
        })
        .unwrap();
    cx.run_until_parked();
    for missed in [1, 0] {
        log.lock().unwrap().missed = missed;
        cx.background_executor.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, win, cx| {
            win.render_frame(cx);
            assert_eq!(win.try_find("ssh-waiting").is_some(), missed == 1);
        })
        .unwrap();
    }
    tx.try_send(b"top-secret command output".to_vec()).unwrap();
    drop(tx);
    cx.run_until_parked();
    cx.update_window(window, |_, win, cx| {
        win.render_frame(cx);
        assert!(shell.read(cx).recording.is_none());
        assert!(
            shell
                .read(cx)
                .session_end_message()
                .contains("private-name")
        );
        win.click("ssh-details", cx);
        win.render_frame(cx);
        assert!(win.find("ssh-details-events").visible());
        win.click("open-ssh-log", cx);
        win.render_frame(cx);
        assert!(win.find("ssh-log-highlight").visible());
        assert!(win.find("ssh-log-folder").visible());
        win.close_dialog(cx);
        win.render_frame(cx);
        win.click("download-ssh-log", cx);
        win.render_frame(cx);
        assert!(win.find("ssh-log-highlight").visible());
        win.simulate_next_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.did_prompt_for_new_path());
    let download = temp.path().join("before-disconnect.txt");
    cx.simulate_new_path_selection(|_| Some(download.clone()));
    cx.run_until_parked();
    let downloaded = fs::read_to_string(download).unwrap();
    assert!(downloaded.contains("10054") && !downloaded.contains("secret"));
    cx.update_window(window, |_, win, cx| {
        win.close_dialog(cx);
        let history = shell.update(cx, |s, cx| s.before_ssh_reconnect(cx).unwrap());
        assert!(history.contains("top-secret"));
        win.remove_window();
    })
    .unwrap();
    drop((shell, workspace));
    cx.run_until_parked();
    let (second, next) = cx
        .update(|cx| Workspace::workspace_window(folder, cx))
        .await
        .unwrap();
    cx.run_until_parked();
    cx.update_window(second, |_, win, cx| {
        next.update(cx, |w, cx| w.perform(Item::Diagnostics, win, cx));
        win.render_frame(cx);
        win.click(("ssh-disconnect", 0usize), cx);
        win.render_frame(cx);
        assert!(win.find("ssh-log-highlight").visible());
        win.click("save-ssh-report", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_new_path());
    let export = temp.path().join("report.txt");
    cx.simulate_new_path_selection(|_| Some(export.clone()));
    cx.run_until_parked();
    let text = fs::read_to_string(export).unwrap();
    assert!(
        text.contains("10054") && text.contains(&itinavis::label("terminal.ssh_log.connected"))
    );
    assert!(
        !text.contains("private-name") && !text.contains("127.0.0.1") && !text.contains("secret")
    );
}

#[test]
fn disk_and_report_cannot_capture_server_text_or_input() {
    let dir = tempfile::tempdir().unwrap();
    let secret = "sample-user@host.test 192.0.2.3 /home/secret command password";
    let now = super::timestamp_ms();
    for reason in [
        SessionEnd::ServerDisconnected(secret.into()),
        SessionEnd::Network {
            message: secret.into(),
            code: Some(10054),
        },
        SessionEnd::Signaled {
            signal: secret.into(),
            message: secret.into(),
            code: Some(137),
        },
        SessionEnd::PluginFailed(secret.into()),
        SessionEnd::Failed(secret.into()),
    ] {
        let log = Incident::new(
            ConnectionLog {
                plugin_version: [0, 7, 2],
                interval_secs: 30,
                limit: 6,
                last_reply_ms: Some(now - 1234),
                events: vec![
                    (now - 1250, ConnectionEvent::Missed(1)),
                    (now - 1234, ConnectionEvent::Resumed),
                ],
                ..Default::default()
            },
            Some(&reason),
        );
        log.save(dir.path()).unwrap();
        let data = fs::read_to_string(dir.path().join(file_name(log.number))).unwrap();
        for word in secret.split_whitespace() {
            assert!(!data.contains(word));
        }
    }
    let logs = recent(dir.path()).unwrap();
    assert_eq!(logs.len(), 5);
    let text = report(&logs);
    assert!(text.contains("10054") && text.contains(&super::time(now - 1234)));
    assert!(text.contains("Keepalive 30 s") && text.contains("SSH 0.7.2"));
    for word in secret.split_whitespace() {
        assert!(!text.contains(word));
    }
    assert_eq!(text.matches('▶').count(), 5);
}

#[test]
fn rotation_keeps_newest_and_leaves_other_files_alone() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("notes.json"), "other").unwrap();
    for _ in 0..MAX_LOGS + 2 {
        Incident::new(ConnectionLog::default(), None)
            .save(dir.path())
            .unwrap();
    }
    let logs = recent(dir.path()).unwrap();
    assert_eq!(logs.len(), MAX_LOGS);
    assert!(logs.windows(2).all(|pair| pair[0].number > pair[1].number));
    assert!(dir.path().join("notes.json").exists());
}

#[test]
fn disconnect_history_expires_without_extending_it_on_retry() {
    let dir = tempfile::tempdir().unwrap();
    let now = super::timestamp_ms();
    let mut log = Incident::at(
        ConnectionLog {
            started_ms: now - 7_200_000,
            last_reply_ms: Some(now - 10),
            events: vec![
                (now - 600_001, ConnectionEvent::Missed(99)),
                (now - 600_000, ConnectionEvent::Missed(1)),
            ],
            ..Default::default()
        },
        None,
        now,
    );
    log.save(dir.path()).unwrap();
    let expiry = log.number + super::RETENTION_MS;
    let saved = recent(dir.path()).unwrap();
    assert_eq!(
        saved[0].trace.events,
        [(now - 600_000, ConnectionEvent::Missed(1))]
    );
    assert!(!report(&saved).contains(&super::time(now - 7_200_000)));
    let exported = dir.path().join("saved-report.txt");
    fs::write(&exported, report(&saved)).unwrap();
    assert_eq!(
        super::retained(dir.path(), expiry - 1).unwrap(),
        [log.number]
    );
    log.attempts
        .push((expiry as i64 - 1, super::Retry::Connected));
    log.save(dir.path()).unwrap();
    assert!(super::retained(dir.path(), expiry).unwrap().is_empty());
    assert!(!dir.path().join(file_name(log.number)).exists());
    assert!(exported.is_file());
}

#[test]
fn size_limit_removes_the_oldest_before_the_count_limit() {
    let dir = tempfile::tempdir().unwrap();
    let now = super::timestamp_ms() as u64;
    for id in 0..34 {
        fs::write(
            dir.path().join(file_name(now - id)),
            vec![0; super::MAX_FILE as usize],
        )
        .unwrap();
    }
    let ids = super::retained(dir.path(), now).unwrap();
    assert_eq!(ids.len() as u64 * super::MAX_FILE, super::MAX_BYTES);
    assert_eq!(ids.first(), Some(&now));
    assert!(!dir.path().join(file_name(now - 32)).exists());
}
