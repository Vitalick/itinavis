//! Hold server traffic on a loopback relay. No socket is closed until the
//! explicit interruption test, and no SSH payload is parsed or replayed.
use super::*;
use itinavis_terminal::ConnectionEvent;
use std::{
    io::Write,
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    thread,
    time::Instant,
};

struct Shell {
    terminal: Terminal,
    paused: Arc<AtomicBool>,
    socket: TcpStream,
    _connection: Connection,
}

fn wait(timeout: Duration, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < timeout, "timed out waiting for SSH");
        thread::sleep(Duration::from_millis(15));
    }
}

impl Shell {
    fn open(mut options: Options, interval: Option<u32>, max: Option<u8>) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server = options.port;
        options.port = listener.local_addr().unwrap().port();
        let trust = itinavis_config::workspace().unwrap().join("known_hosts");
        let records = std::fs::read_to_string(&trust).unwrap();
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(trust)
            .unwrap();
        for line in records
            .lines()
            .filter(|l| l.starts_with(&format!("[127.0.0.1]:{server} ")))
        {
            writeln!(
                file,
                "[127.0.0.1]:{} {}",
                options.port,
                line.split_once(' ').unwrap().1
            )
            .unwrap();
        }
        let paused = Arc::new(AtomicBool::new(false));
        let hold = paused.clone();
        let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, server)).unwrap();
        let mut remote = socket.try_clone().unwrap();
        thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            drop(listener);
            let mut reader = client.try_clone().unwrap();
            let mut writer = remote.try_clone().unwrap();
            thread::spawn(move || {
                let _ = io::copy(&mut reader, &mut writer);
                let _ = writer.shutdown(Shutdown::Both);
            });
            let mut buf = [0; 8192];
            while let Ok(n @ 1..) = remote.read(&mut buf) {
                while hold.load(SeqCst) {
                    thread::sleep(Duration::from_millis(10));
                }
                if client.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            let _ = client.shutdown(Shutdown::Both);
        });
        let transport = Transport {
            keepalive_secs: interval,
            keepalive_max: max,
            ..Transport::default()
        };
        let connection = Connection::open_with_transport(options, None, None, transport).unwrap();
        let terminal = connection
            .terminal_with_size(Emulation::default(), 80, 24)
            .unwrap();
        Self {
            terminal,
            paused,
            socket,
            _connection: connection,
        }
    }

    fn identity(&self, first: bool) -> String {
        if first {
            self.terminal.send(b"cd /tmp\r".to_vec()).unwrap();
        }
        self.terminal
            .send(b"printf '\\nPID-%s:%s-END\\n' \"$$\" \"$PWD\"\r".to_vec())
            .unwrap();
        let mut bytes = Vec::new();
        let output = self.terminal.output();
        let mut result = None;
        wait(Duration::from_secs(8), || {
            while let Ok(data) = output.try_recv() {
                bytes.extend(data);
            }
            let text = String::from_utf8_lossy(&bytes);
            result = text
                .lines()
                .find(|line| line.starts_with("PID-") && line.ends_with(":/tmp-END"))
                .map(str::to_owned);
            result.is_some()
        });
        result.unwrap()
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        self.paused.store(false, SeqCst);
        let _ = self.socket.shutdown(Shutdown::Both);
    }
}

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1"]
fn continuity() {
    let options = fixture();
    let interval = std::env::var_os("ITINAVIS_TEST_FULL_KEEPALIVE")
        .is_none()
        .then_some(1);
    let tick = Duration::from_secs(interval.unwrap_or(30).into());
    for count in [2, 14] {
        let sessions: Vec<_> = (0..count)
            .map(|_| Shell::open(options.clone(), interval, None))
            .collect();
        let identities: Vec<_> = sessions.iter().map(|s| s.identity(true)).collect();
        let verify = || {
            for (s, id) in sessions.iter().zip(&identities) {
                assert_eq!(s.identity(false), *id);
                assert_eq!(s.terminal.connection_log().unwrap().missed, 0);
            }
        };
        thread::sleep(tick * 3 + Duration::from_millis(200));
        for s in &sessions {
            let log = s.terminal.connection_log().unwrap();
            assert!(
                log.events
                    .iter()
                    .filter(|(_, event)| *event == ConnectionEvent::Probe)
                    .count()
                    >= 2
            );
            assert!(log.last_reply_ms.is_some());
        }
        verify();
        for misses in [1, 2] {
            for s in &sessions[..count / 2] {
                s.paused.store(true, SeqCst);
            }
            wait(tick * (misses + 3), || {
                sessions[..count / 2]
                    .iter()
                    .all(|s| s.terminal.connection_log().unwrap().missed >= misses)
            });
            for s in &sessions[count / 2..] {
                assert_eq!(s.terminal.connection_log().unwrap().missed, 0);
            }
            for s in &sessions[..count / 2] {
                s.paused.store(false, SeqCst);
            }
            verify();
            for s in &sessions[..count / 2] {
                assert!(
                    s.terminal
                        .connection_log()
                        .unwrap()
                        .events
                        .iter()
                        .any(|(_, e)| *e == ConnectionEvent::Resumed)
                );
            }
        }
        sessions[0].socket.shutdown(Shutdown::Both).unwrap();
        wait(Duration::from_secs(5), || {
            sessions[0].terminal.output().is_closed()
        });
        assert!(matches!(
            sessions[0].terminal.end_reason(),
            Some(SessionEnd::ConnectionClosed | SessionEnd::Network { .. })
        ));
        assert_eq!(sessions[1].identity(false), identities[1]);
        eprintln!(
            "{count} OpenSSH sessions retained PIDs and working directories across idle and delayed replies"
        );
    }
    let limited = Shell::open(options, Some(1), Some(2));
    limited.paused.store(true, SeqCst);
    wait(Duration::from_secs(8), || {
        limited.terminal.output().is_closed()
    });
    assert_eq!(
        limited.terminal.end_reason(),
        Some(&SessionEnd::KeepaliveTimeout {
            missed: 2,
            limit: 2
        })
    );
    assert_eq!(limited.terminal.connection_log().unwrap().missed, 2);
}
