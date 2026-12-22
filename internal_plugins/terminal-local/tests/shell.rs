use itinavis_terminal::{Emulation, Session, SessionEnd};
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

#[cfg(windows)]
#[test]
#[ignore = "Set ITINAVIS_TEST_PWSH to pwsh.exe with PSReadLine 2.4.5"]
fn live_psreadline_inline_history() {
    use itinavis_terminal::Scheme;
    let tmp = tempfile::tempdir().unwrap();
    let command = Command::new(std::env::var_os("ITINAVIS_TEST_PWSH").unwrap()).args([
        "-NoLogo",
        "-NoProfile",
        "-NoExit",
        "-Command",
        "Import-Module PSReadLine -RequiredVersion 2.4.5; \
         Set-PSReadLineOption -HistorySavePath (Join-Path $PWD 'history.txt') \
         -PredictionSource History -PredictionViewStyle InlineView; \
         Set-PSReadLineKeyHandler -Key RightArrow -Function ForwardChar; \
         function prompt { 'ready> ' }",
    ]);
    let session = Terminal::open(&command, tmp.path(), Emulation::Xterm256).unwrap();
    let output = session.output();
    let mut parser = vt100::Parser::new_with_callbacks(24, 80, 20, Replies::default());
    let mut wait = |input: &[u8], line: &str, dim: bool| {
        if !input.is_empty() {
            session.send(input.to_vec()).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(Instant::now() < deadline, "waiting for {line:?}, dim={dim}");
            let Ok(data) = output.try_recv() else {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            };
            parser.process(&data);
            let replies = std::mem::take(&mut parser.callbacks_mut().0);
            if !replies.is_empty() {
                session.send(replies).unwrap();
            }
            let screen = parser.screen();
            let (row, _) = screen.cursor_position();
            if screen.contents().trim_end().ends_with(line)
                && screen.cell(row, 16).unwrap().dim() == dim
            {
                for scheme in [Scheme::Light, Scheme::Dark] {
                    let palette = scheme.palette(0, 0, false);
                    let (text, runs) = palette.render(screen, false);
                    if dim {
                        let start = text.rfind("avis-history").unwrap();
                        let (_, style) = runs
                            .iter()
                            .find(|(range, _)| range.contains(&start))
                            .unwrap();
                        assert_ne!(style.foreground(), palette.plain().foreground());
                        assert_eq!(style.background(), palette.plain().background());
                    }
                }
                break;
            }
        }
    };
    wait(b"", "ready>", false);
    wait(
        b"echo itinavis-history\r",
        "itinavis-history\nready>",
        false,
    );
    wait(b"echo itin", "ready> echo itinavis-history", true);
    wait(b"\x1b[C", "ready> echo itinavis-history", false);
    wait(b"\r", "itinavis-history\nready>", false);
    wait(b"echo itin", "ready> echo itinavis-history", true);
    wait(b"\x03", "ready>", false);
    wait(b"echo next-command", "ready> echo next-command", false);
}

#[test]
fn shell_exit_status_is_ready_after_the_last_output() {
    let tmp = tempfile::tempdir().unwrap();
    for code in [0, 7] {
        let session = Terminal::open(&shell(), tmp.path(), Emulation::default()).unwrap();
        let command = format!("echo final-output\rexit {code}\r");
        session.send(command.into_bytes()).unwrap();
        assert!(receive_until(&session, None).contains("final-output"));
        assert_eq!(session.end_reason(), Some(&SessionEnd::Exited(code)));
    }
}

#[test]
#[cfg(unix)]
fn signal_termination_does_not_invent_an_exit_code() {
    let tmp = tempfile::tempdir().unwrap();
    let session = Terminal::open(&shell(), tmp.path(), Emulation::default()).unwrap();
    session.send(b"kill -KILL $$\n".to_vec()).unwrap();
    receive_until(&session, None);
    assert!(matches!(
        session.end_reason(),
        Some(SessionEnd::Signaled { signal, code: None, .. }) if !signal.is_empty()
    ));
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
