//! Live checks for the disposable loopback fixture in testing/docker.
use super::{
    Answer, AuthMethod, Connection, Guide, LoginEvent, Options, Prompt, Stage, client, connect_with,
};
use itinavis_files::{Kind, Location};
use itinavis_terminal::{Emulation, Session};
use std::io::{self, Read};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 to create an isolated server and known_hosts"]
fn live_openssh() {
    let workspace = PathBuf::from(std::env::var_os("ITINAVIS_WORKSPACE").unwrap());
    assert!(workspace.join("known_hosts").is_file());
    itinavis_config::set_workspace(workspace.clone()).unwrap();
    let options = Options {
        host: std::env::var("ITINAVIS_TEST_SSH_HOST").unwrap(),
        port: std::env::var("ITINAVIS_TEST_SSH_PORT")
            .unwrap()
            .parse()
            .unwrap(),
        user: std::env::var("ITINAVIS_TEST_SSH_USER").unwrap(),
        password: std::env::var("ITINAVIS_TEST_SSH_PASSWORD").unwrap(),
        private_key: None,
        agent: None,
        challenges: None,
        trusted_fingerprint: None,
    };
    assert_eq!(options.host, "127.0.0.1");
    assert!(!options.password.is_empty());
    let connection = login_with_prompt(options.clone());
    let home = connection.files().unwrap();
    let folder = home.at(home
        .path
        .join(format!("itinavis-test-{:032x}", rand::random::<u128>())));
    home.source.create_dir(&folder.path).unwrap();
    check_sftp(&folder);
    check_interruption(&folder, options, &workspace.join("known_hosts"));
    home.source.remove(&folder.path, Kind::Folder).unwrap();
    let output = connection
        .execute(
            "printf 'it-out'; printf 'it-err' >&2; exit 29",
            Duration::from_secs(10),
        )
        .unwrap();
    assert_eq!(output.stdout, b"it-out");
    assert_eq!(output.stderr, b"it-err");
    assert_eq!(output.status, 29);
    eprintln!("OpenSSH exec preserved stdout, stderr and exit status");
    check_pty(&connection);
    assert!(home.source.transfer_info(&folder.path).unwrap().is_none());
}

fn login_with_prompt(mut options: Options) -> Connection {
    // Test the same interactive path used by file tabs. Never consult the
    // developer's own agent or home directory on this disposable server.
    let (events, rx) = async_channel::bounded(8);
    let password = zeroize::Zeroizing::new(std::mem::take(&mut options.password));
    let guide = Guide {
        managed: Vec::new(),
        method: AuthMethod::Password,
        host: options.host.clone(),
        keys: Vec::new(),
        preferred: None,
        events,
    };
    let receiver = std::thread::spawn(move || {
        let mut stages = Vec::new();
        let mut accepted = false;
        while let Ok(event) = rx.recv_blocking() {
            match event {
                LoginEvent::Stage(stage) => stages.push(stage),
                LoginEvent::Prompt(
                    Prompt::Password {
                        second_factor: false,
                        ..
                    },
                    reply,
                ) => {
                    assert_eq!(
                        stages,
                        [
                            Stage::Network,
                            Stage::Handshake,
                            Stage::HostKey,
                            Stage::Password
                        ]
                    );
                    reply.try_send(Answer::Secret(password.clone())).unwrap();
                }
                LoginEvent::Accepted(AuthMethod::Password, None) => accepted = true,
                _ => panic!("unexpected OpenSSH login event"),
            }
        }
        assert!(accepted);
    });
    let result = Connection::open_guided(options, None, Some(guide));
    receiver.join().unwrap();
    eprintln!("Verified host before interactive password prompt and authenticated");
    result.unwrap()
}

fn check_sftp(folder: &Location) {
    let source = &folder.source;
    let path = folder.path.join("байты + spaces.bin");
    let renamed = folder.path.join("renamed.bin");
    let data: Vec<u8> = (0..=255).cycle().take(2 * 1024 * 1024 + 17).collect();
    source.write_new(&path, &mut data.as_slice()).unwrap();
    let mut downloaded = Vec::new();
    source
        .open(&path)
        .unwrap()
        .read_to_end(&mut downloaded)
        .unwrap();
    assert_eq!(data.len(), downloaded.len());
    assert!(data == downloaded, "binary SFTP transfer changed bytes");
    assert_eq!(
        source
            .write_new(&path, &mut io::empty())
            .unwrap_err()
            .kind(),
        io::ErrorKind::AlreadyExists
    );
    source.rename_new(&path, &renamed).unwrap();
    assert!(source.transfer_info(&path).unwrap().is_none());
    let items = source.list(&folder.path).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].path, renamed);
    assert_eq!(items[0].size, Some(data.len() as u64));
    source.remove(&renamed, Kind::File).unwrap();
    assert!(source.list(&folder.path).unwrap().is_empty());
    eprintln!(
        "SFTP upload, download, collision, rename and delete verified ({} bytes)",
        data.len()
    );
}

struct CutAfter {
    remaining: usize,
    socket: Option<TcpStream>,
}

impl Read for CutAfter {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0
            && let Some(socket) = self.socket.take()
        {
            socket.shutdown(Shutdown::Both)?;
            self.remaining = 256 * 1024;
        }
        let n = self.remaining.min(buf.len());
        self.remaining -= n;
        buf[..n].fill(42);
        Ok(n)
    }
}

fn interruptible(options: Options, trust: &Path) -> (Connection, TcpStream) {
    // Use the ordinary SSH handshake and SFTP driver with a second socket.
    // Its duplicate lets us drop the network mid-send without stopping sshd.
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, options.port)).unwrap();
    let control = stream.try_clone().unwrap();
    stream.set_nonblocking(true).unwrap();
    let channel = connect_with(
        options,
        trust.to_owned(),
        move |config, handler| async move {
            let wire = tokio::net::TcpStream::from_std(stream)?;
            client::connect_stream(config, wire, handler).await
        },
    )
    .unwrap();
    (channel, control)
}

fn check_interruption(folder: &Location, options: Options, trust: &Path) {
    let (channel, control) = interruptible(options.clone(), trust);
    let mut input = CutAfter {
        remaining: 256 * 1024,
        socket: Some(control),
    };
    let interrupted = channel.files().unwrap();
    let name = folder.path.join("must-not-be-published.bin");
    let result = interrupted.source.write_new(&name, &mut input);
    assert!(input.socket.is_none(), "transfer failed before disconnect");
    assert!(result.is_err(), "interrupted upload reported success");
    assert!(folder.source.transfer_info(&name).unwrap().is_none());
    // The failed transport cannot delete a staged partial. Remove only parts
    // inside this test's newly created directory using the healthy session.
    for item in folder.source.list(&folder.path).unwrap() {
        let leaf = item.path.file_name().unwrap().to_str().unwrap();
        assert!(leaf.starts_with(".itinavis-") && leaf.ends_with(".part"));
        folder.source.remove(&item.path, Kind::File).unwrap();
    }
    assert!(folder.source.list(&folder.path).unwrap().is_empty());
    eprintln!("SFTP interrupted after 256 KiB without publishing the destination");

    // A disconnected reader must report an error rather than a valid short file.
    let (channel, control) = interruptible(options, trust);
    let interrupted = channel.files().unwrap();
    let length = 2 * 1024 * 1024;
    folder
        .source
        .write_new(&name, &mut io::repeat(7).take(length))
        .unwrap();
    let mut reader = interrupted.source.open(&name).unwrap();
    reader.read_exact(&mut [0; 8192]).unwrap();
    control.shutdown(Shutdown::Both).unwrap();
    assert!(io::copy(&mut reader, &mut io::sink()).is_err());
    let mut retry = folder.source.open(&name).unwrap();
    assert_eq!(io::copy(&mut retry, &mut io::sink()).unwrap(), length);
    folder.source.remove(&name, Kind::File).unwrap();
    eprintln!("SFTP download interruption and retry verified");
}

fn check_pty(connection: &Connection) {
    let pty = connection.terminal_with_type(Emulation::Xterm256).unwrap();
    pty.resize(117, 37).unwrap();
    pty.send(b"printf 'it-%s-%s-' pty \"$TERM\"; stty size; exit 23\r".to_vec())
        .unwrap();
    let output = connection.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut bytes = Vec::new();
            while let Some(data) = pty.recv().await {
                bytes.extend_from_slice(&data);
                assert!(bytes.len() < 64 * 1024, "unexpected volume of PTY output");
            }
            bytes
        })
        .await
        .unwrap()
    });
    let text = String::from_utf8_lossy(&output);
    assert!(
        text.contains("it-pty-xterm-256color-37 117"),
        "PTY TERM or size mismatch"
    );
    assert_eq!(pty.exit_code(), Some(23));
    eprintln!("OpenSSH PTY TERM, 117x37 resize, shell input and exit status verified");
}
