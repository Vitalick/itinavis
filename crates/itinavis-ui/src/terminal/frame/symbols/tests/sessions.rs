//! Run the same prompt samples through a real local PTY and loopback SSH.
use crate::terminal::Shell;
use gpui_kit::{AppContext, TestAppContext, WeakEntity};
use itinavis_terminal::{Selection, Session};
use std::{
    env,
    path::PathBuf,
    time::{Duration, Instant},
};

const LINES: [&str; 3] = ["AB", "A🙂B", "A👩‍💻B"];

fn check(cx: &mut TestAppContext, session: impl Session) {
    cx.background_executor.allow_parking();
    cx.update(gpui_kit::init);
    let shell = cx.new(|cx| Shell::new(session, "symbols".into(), WeakEntity::new_invalid(), cx));
    let start = Instant::now();
    loop {
        cx.run_until_parked();
        let ready = cx.update(|cx| {
            let view = shell.read(cx);
            let screen = view.parser.screen();
            let copied = Selection::new((0, 0), (2, 3), false).text(screen);
            if copied == LINES.join("\n") {
                for (row, col) in [(0, 2), (1, 3), (2, 3)] {
                    assert_eq!(screen.cell(row, col).unwrap().contents(), "B");
                }
                return true;
            }
            assert!(
                !view.closed && start.elapsed() < Duration::from_secs(12),
                "{copied:?}"
            );
            false
        });
        if ready {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
        cx.background_executor
            .advance_clock(Duration::from_millis(10));
    }
}

#[gpui_kit::test]
#[ignore = "Requires a native PTY"]
fn live_local_terminal_symbols(cx: &mut TestAppContext) {
    let cwd = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let command = itinavis_local::Command::new(
        PathBuf::from(env::var_os("SystemRoot").unwrap())
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
    )
    .args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        &format!(
            "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); [Console]::Write('{}')",
            LINES.join("\r\n")
        ),
    ]);
    #[cfg(not(windows))]
    let command = itinavis_local::Command::new("/bin/sh")
        .args(["-c", &format!("printf '%s' '{}'", LINES.join("\n"))]);
    check(
        cx,
        itinavis_local::Terminal::open(&command, cwd.path(), Default::default()).unwrap(),
    );
}

#[gpui_kit::test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 -CallbackOnly or the Linux loopback fixture"]
fn live_ssh_terminal_symbols(cx: &mut TestAppContext) {
    use itinavis_ssh::{Connection, Options};
    let root = PathBuf::from(env::var_os("ITINAVIS_WORKSPACE").unwrap());
    assert!(root.join("known_hosts").is_file());
    itinavis_config::set_workspace(root).unwrap();
    assert_eq!(env::var("ITINAVIS_TEST_SSH_HOST").unwrap(), "127.0.0.1");
    let ssh = Connection::open(Options {
        host: "127.0.0.1".into(),
        port: env::var("ITINAVIS_TEST_SSH_PORT").unwrap().parse().unwrap(),
        user: env::var("ITINAVIS_TEST_SSH_USER").unwrap(),
        password: env::var("ITINAVIS_TEST_SSH_PASSWORD").unwrap(),
        agent: None,
        private_key: None,
        trusted_fingerprint: None,
        challenges: None,
    })
    .unwrap();
    let remote = ssh.terminal_with_size(Default::default(), 80, 24).unwrap();
    remote
        .send(format!("PS1=''; printf '\\033[2J\\033[H{}'\r", LINES.join("\\n")).into_bytes())
        .unwrap();
    check(cx, remote);
}
