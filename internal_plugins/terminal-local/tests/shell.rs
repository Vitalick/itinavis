use itinavis_terminal::{Emulation, Session};
use itinavis_terminal_local::{Command, Terminal};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Replies(Vec<u8>);

impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        _i1: Option<u8>,
        _i2: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        if params == [&[6]] && c == 'n' {
            let (r, c) = screen.cursor_position();
            self.0
                .extend_from_slice(format!("\x1b[{};{}R", r + 1, c + 1).as_bytes());
        }
    }
}

fn receive_until(session: &Terminal, marker: Option<&str>) -> String {
    let output = session.output();
    let mut parser = vt100::Parser::new_with_callbacks(50, 128, 100, Replies::default());
    let start = Instant::now();
    loop {
        match output.try_recv() {
            Ok(data) => {
                parser.process(&data);
                let replies = std::mem::take(&mut parser.callbacks_mut().0);
                if !replies.is_empty() {
                    let _ = session.send(replies);
                }
                if marker.is_some_and(|s| parser.screen().contents().contains(s)) {
                    break;
                }
            }
            Err(async_channel::TryRecvError::Closed) => break,
            Err(async_channel::TryRecvError::Empty) => {
                std::thread::sleep(Duration::from_millis(10))
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "timeout waiting for {marker:?}: {}",
            parser.screen().contents()
        );
    }
    parser.screen().contents()
}

fn shell() -> Command {
    #[cfg(windows)]
    {
        Command::new(std::env::var_os("COMSPEC").unwrap()).args(["/d", "/q"])
    }
    #[cfg(unix)]
    {
        Command::new("/bin/sh").args(["-i"])
    }
}

#[test]
fn interactive_session_preserves_state_resizes_and_reports_exit() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path().join("проба 2026");
    std::fs::create_dir(&cwd).unwrap();
    let session = Terminal::open(&shell(), &cwd, Emulation::Xterm256).unwrap();
    assert!(session.pid().is_some());
    session.resize(120, 40).unwrap();
    #[cfg(windows)]
    let (a, b) = (
        "set ITINAVIS_T=12345\recho >step-%ITINAVIS_T%\recho step-%ITINAVIS_T%\r",
        "echo end-%ITINAVIS_T%\rexit 17\r",
    );
    #[cfg(unix)]
    let (a, b) = (
        "ITINAVIS_T=12345\ntouch step-$ITINAVIS_T\necho step-$ITINAVIS_T\n",
        "echo end-$ITINAVIS_T\nexit 17\n",
    );
    session.send(a.as_bytes().to_vec()).unwrap();
    let output = receive_until(&session, Some("step-12345"));
    assert!(output.contains("step-12345"), "{output}");
    assert!(cwd.join("step-12345").is_file());
    session.send(b.as_bytes().to_vec()).unwrap();
    let output = receive_until(&session, None);
    assert!(output.contains("end-12345"), "{output}");
    assert_eq!(session.exit_code(), Some(17));
    assert!(!session.can_send());
}

#[test]
fn dropping_one_session_stops_its_reader_and_preserves_a_second_shell() {
    let tmp = tempfile::tempdir().unwrap();
    let first = Terminal::open(&shell(), tmp.path(), Emulation::Vt100).unwrap();
    let second = Terminal::open(&shell(), tmp.path(), Emulation::Xterm).unwrap();
    assert_ne!(first.pid(), second.pid());
    let output = first.output();
    drop(first);
    let start = Instant::now();
    while !output.is_closed() {
        let _ = output.try_recv();
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(second.can_send());
}

#[test]
fn invalid_executable_or_folder_does_not_run_a_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(Terminal::open(&shell(), &tmp.path().join("missing"), Emulation::default()).is_err());
    assert!(
        Terminal::open(
            &Command::new(tmp.path().join("absent-exe")),
            tmp.path(),
            Emulation::default()
        )
        .is_err()
    );
}
