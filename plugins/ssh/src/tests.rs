use super::*;
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};

use itinavis_files::{Kind, LocalFiles};
use russh::{
    ChannelId, Pty,
    keys::{Algorithm, PrivateKey},
    server::{self, Auth, ChannelOpenHandle, Session as ServerSession},
};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, Status, StatusCode,
};

#[test]
fn host_patterns_cannot_be_recorded() {
    let options = Options {
        host: "localhost,*.example".into(),
        port: 22,
        user: "test".into(),
        password: String::new(),
        private_key: None,
        agent: None,
        challenges: None,
        trusted_fingerprint: None,
    };
    assert!(matches!(connect(options), Err(ConnectError::Io(_))));
}

#[test]
fn terminal_disconnects_preserve_timeout_and_network_errors() {
    let timeout = ConnectError::Ssh(russh::Error::KeepaliveTimeout);
    assert_eq!(terminal::disconnect_reason(&timeout), SessionEnd::TimedOut);
    let reset = ConnectError::Ssh(russh::Error::IO(io::Error::new(
        io::ErrorKind::ConnectionReset,
        "reset by peer",
    )));
    assert_eq!(
        terminal::disconnect_reason(&reset),
        SessionEnd::Network {
            message: "reset by peer".into(),
            code: None
        }
    );
}

#[test]
fn ssh_sftp_and_pty_share_one_connection() {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    let mut options = Options {
        host: "127.0.0.1".into(),
        port: 2222,
        user: "user".into(),
        password: "example".into(),
        private_key: None,
        agent: None,
        challenges: None,
        trusted_fingerprint: None,
    };
    let host = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let fingerprint = host.public_key().fingerprint(HashAlg::Sha256).to_string();
    let host_public = host.public_key().to_openssh().unwrap();
    let config = Arc::new(server::Config {
        keys: vec![host],
        auth_rejection_time: Duration::ZERO,
        ..Default::default()
    });
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("known_hosts");
    let fail_io = Arc::new(AtomicBool::new(false));
    let attempt = |options| {
        connect_with(options, path.clone(), |client_config, handler| {
            let (socket, peer) = tokio::io::duplex(128 * 1024);
            let config = config.clone();
            let fail_io = fail_io.clone();
            tokio::spawn(async move {
                let session = server::run_stream(
                    config.clone(),
                    socket,
                    Echo {
                        nested: Some(config),
                        fail_io,
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
                let _ = session.await;
            });
            client::connect_stream(client_config, handler.observe(peer), handler)
        })
    };
    match attempt(options.clone()) {
        Err(ConnectError::UnknownKey(key)) => assert_eq!(key, fingerprint),
        other => panic!("missing trust prompt: {:?}", other.err()),
    }
    options.trusted_fingerprint = Some("wrong".into());
    assert!(matches!(
        attempt(options.clone()),
        Err(ConnectError::ChangedKey(_))
    ));
    assert!(!path.exists());
    options.trusted_fingerprint = Some(fingerprint.clone());
    let connection = attempt(options.clone()).unwrap();
    assert!(
        matches!(connection.jump(options.clone(),path.clone()),Err(ConnectError::Io(e)) if e.kind()==io::ErrorKind::InvalidInput)
    );
    let mut through = options.clone();
    through.host = "private.example".into();
    through.trusted_fingerprint = None;
    let nested_path = home.path().join("nested_hosts");
    assert!(matches!(
        connection.jump(through.clone(), nested_path.clone()),
        Err(ConnectError::UnknownKey(_))
    ));
    through.trusted_fingerprint = Some(fingerprint.clone());
    let inner = connection.jump(through, nested_path.clone()).unwrap();
    assert!(inner.files().is_ok());
    assert!(
        matches!(inner.jump(options.clone(),nested_path),Err(ConnectError::Io(e)) if e.kind()==io::ErrorKind::InvalidInput)
    );
    let Session { folder, terminal } = connection.both().unwrap();
    assert!(path.exists());
    options.trusted_fingerprint = None;
    options.password.clear();
    let (sender, receiver) = async_channel::bounded::<Challenge>(1);
    let mut interactive = options.clone();
    interactive.challenges = Some(sender);
    let responder = std::thread::spawn(move || {
        let challenge = receiver.recv_blocking().unwrap();
        assert_eq!(challenge.prompts, ["Password", "Code"]);
        assert!(!challenge.answer(vec!["missing".into()]));
        assert!(challenge.answer(vec!["example".into(), "123456".into()]));
    });
    assert!(attempt(interactive).is_ok());
    responder.join().unwrap();
    let (sender, receiver) = async_channel::bounded::<Challenge>(1);
    drop(receiver);
    let mut cancelled = options.clone();
    cancelled.challenges = Some(sender);
    assert!(matches!(
        attempt(cancelled),
        Err(ConnectError::Authentication)
    ));
    assert!(matches!(
        attempt(options.clone()),
        Err(ConnectError::Authentication)
    ));
    let key_path = home.path().join("id_ed25519");
    let identity = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    identity
        .write_openssh_file(&key_path, keys::ssh_key::LineEnding::LF)
        .unwrap();
    options.private_key = Some(key_path);
    let mut second_options = options.clone();
    second_options.port = 2223;
    second_options.trusted_fingerprint = Some(fingerprint);
    let second = attempt(second_options).unwrap().both().unwrap();
    let records = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{records}@revoked * {host_public}\n")).unwrap();
    assert!(matches!(
        attempt(options.clone()),
        Err(ConnectError::RevokedKey(_))
    ));
    let other = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    std::fs::write(
        &path,
        format!(
            "[127.0.0.1]:{} {}\n",
            options.port,
            other.public_key().to_openssh().unwrap()
        ),
    )
    .unwrap();
    assert!(matches!(attempt(options), Err(ConnectError::ChangedKey(_))));

    let receive = || {
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(5), terminal.recv())
                .await
                .unwrap()
                .unwrap()
        })
    };
    terminal.send(b"initial-size\r".to_vec()).unwrap();
    assert_eq!(receive(), b"xterm-256color 80x24");
    terminal.resize(97, 33).unwrap();
    terminal.send(b"pwd\r".to_vec()).unwrap();
    assert_eq!(receive(), b"97x33");
    assert_eq!(receive(), b"pwd\r");
    let another = connection
        .terminal_with_size(itinavis_terminal::Emulation::Vt220, 137, 42)
        .unwrap();
    another.send(b"initial-size\r".to_vec()).unwrap();
    assert_eq!(
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(5), another.recv())
                .await
                .unwrap()
                .unwrap()
        }),
        b"vt220 137x42"
    );
    another.send(b"separate".to_vec()).unwrap();
    terminal.send(b"original".to_vec()).unwrap();
    assert_eq!(receive(), b"original");
    assert_eq!(
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(5), another.recv())
                .await
                .unwrap()
                .unwrap()
        }),
        b"separate"
    );
    another.send(b"exit 23\r".to_vec()).unwrap();
    let end = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), another.recv())
            .await
            .unwrap()
    });
    assert!(end.is_none());
    assert_eq!(itinavis_terminal::Session::exit_code(&another), Some(23));
    assert_eq!(
        itinavis_terminal::Session::end_reason(&another),
        Some(&SessionEnd::Exited(23))
    );

    assert_eq!(folder.path, Path::new("/home/test"));
    check_size_map(&folder.at("/map".into()));
    let local = Location {
        source: Arc::new(LocalFiles),
        path: home.path().join("тест.bin"),
    };
    let payload: Vec<u8> = (0..=255).cycle().take(350_000).collect();
    std::fs::write(&local.path, &payload).unwrap();
    local.copy_into(&folder).unwrap();
    assert_eq!(
        local.copy_into(&folder).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    let listed = folder.source.list(&folder.path).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].kind, Kind::File);
    let same_server = connection.files().unwrap();
    assert!(!Arc::ptr_eq(&folder.source, &same_server.source));
    assert!(folder.same_storage(&same_server));
    assert!(!folder.same_storage(&second.folder));
    let error =
        itinavis_files::copy_items(&folder, listed.clone(), &same_server, &Default::default())
            .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    let file = folder.at(listed[0].path.clone());
    assert!(!file.source.is_link(&file.path).unwrap());
    let progress = itinavis_files::CopyProgress::default();
    itinavis_files::copy_items(&folder, listed, &second.folder, &progress).unwrap();
    assert_eq!(progress.bytes(), (350_000, Some(350_000)));
    let destination = tempfile::tempdir().unwrap();
    second
        .folder
        .at(file.path.clone())
        .copy_into(&local.at(destination.path().into()))
        .unwrap();
    assert_eq!(
        std::fs::read(destination.path().join("тест.bin")).unwrap(),
        payload
    );
    // Exercise the same conflict and validation path as the interactive worker,
    // including two independent SFTP sessions with identical absolute paths.
    let download = local.at(destination.path().into());
    verified_replacement(&download, &folder, &payload, &fail_io);
    verified_replacement(&folder, &second.folder, &payload, &fail_io);
    verified_replacement(&second.folder, &download, &payload, &fail_io);
    let mut received = Vec::new();
    file.source
        .open(&file.path)
        .unwrap()
        .read_to_end(&mut received)
        .unwrap();
    assert_eq!(payload.len(), received.len());
    assert_eq!(received, payload);
    let renamed = file.rename("новое имя.bin".as_ref()).unwrap();
    assert_eq!(renamed, folder.path.join("новое имя.bin"));
    let listed = folder.source.list(&folder.path).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path, renamed);
    file.source
        .write_new(&file.path, &mut &b"keep"[..])
        .unwrap();
    let moved = folder.at(renamed);
    assert_eq!(
        moved.rename("тест.bin".as_ref()).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    for (location, expected) in [(&file, b"keep".as_slice()), (&moved, payload.as_slice())] {
        let mut contents = Vec::new();
        location
            .source
            .open(&location.path)
            .unwrap()
            .read_to_end(&mut contents)
            .unwrap();
        assert_eq!(contents, expected);
    }
    moved.source.remove(&moved.path, Kind::File).unwrap();
    file.source.remove(&file.path, Kind::File).unwrap();
    let mut failing = b"partial".as_slice().chain(Broken);
    assert!(file.source.write_new(&file.path, &mut failing).is_err());
    assert!(folder.source.list(&folder.path).unwrap().is_empty());
    terminal.send(b"ls\r".to_vec()).unwrap();
    assert_eq!(receive(), b"ls\r");
    terminal.send(b"drop-transport\r".to_vec()).unwrap();
    runtime.block_on(async {
        let last = tokio::time::timeout(Duration::from_secs(5), terminal.recv())
            .await
            .unwrap();
        assert!(last.is_none());
    });
    assert_eq!(
        itinavis_terminal::Session::end_reason(&terminal),
        Some(&SessionEnd::ConnectionClosed)
    );
    assert_eq!(itinavis_terminal::Session::exit_code(&another), Some(23));
}

fn verified_replacement(
    source: &Location,
    destination: &Location,
    payload: &[u8],
    fail_io: &AtomicBool,
) {
    use itinavis_files::{
        CopyProgress,
        transfer::{Action, Answer, Decision, Issue, Manifest, Options},
    };
    let main = "тест.bin";
    let extra = "я.bin";
    let bytes = |folder: &Location, file: &str| {
        let mut bytes = Vec::new();
        folder
            .source
            .open(&folder.path.join(file))
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        bytes
    };
    destination
        .source
        .remove(&destination.path.join(main), Kind::File)
        .unwrap();
    for file in [main, extra] {
        destination
            .source
            .write_new(&destination.path.join(file), &mut &b"old"[..])
            .unwrap();
    }
    if destination.source.is_remote() {
        // A failed publish after the backup rename restores the old name.
        let missing = destination.path.join("missing-stage");
        let target = destination.path.join(main);
        assert!(destination.source.replace_file(&missing, &target).is_err());
        assert_eq!(bytes(destination, main), b"old");
        assert_eq!(destination.source.list(&destination.path).unwrap().len(), 2);
    }
    source
        .source
        .write_new(&source.path.join(extra), &mut &b"second"[..])
        .unwrap();
    let items = source.source.list(&source.path).unwrap();
    assert_eq!(items.len(), 2);
    let manifest = Manifest::scan(source.clone(), items, &CopyProgress::default()).unwrap();
    let options = Options {
        verify: true,
        ..Default::default()
    };
    for choice in [Decision::Skip, Decision::Cancel, Decision::Replace] {
        fail_io.store(choice == Decision::Replace, SeqCst);
        let progress = CopyProgress::default();
        std::thread::scope(|scope| {
            let job = scope
                .spawn(|| manifest.execute(Action::Copy, Some(destination), &options, &progress));
            struct Cancel<'a>(&'a CopyProgress);
            impl Drop for Cancel<'_> {
                fn drop(&mut self) {
                    if std::thread::panicking() {
                        self.0.cancel();
                    }
                }
            }
            let _guard = Cancel(&progress);
            let deadline = std::time::Instant::now() + Duration::from_secs(12);
            let mut asked = Vec::new();
            while !job.is_finished() {
                assert!(std::time::Instant::now() < deadline, "timed out: {asked:?}");
                if let Some(q) = progress.question() {
                    asked.push(q.issue);
                    let decision = match q.issue {
                        Issue::File if asked.len() == 1 => {
                            assert!(!q.can_compare());
                            choice.clone()
                        }
                        Issue::Failure(_) if choice == Decision::Replace && asked.len() == 2 => {
                            // The connection failed partway through this file. No temporary
                            // file remains and the old version can still be read.
                            assert_eq!(bytes(destination, main), b"old");
                            assert_eq!(
                                destination.source.list(&destination.path).unwrap().len(),
                                2
                            );
                            Decision::Retry
                        }
                        _ => panic!("unexpected transfer question {q:?}"),
                    };
                    assert!(progress.answer(
                        q.id,
                        Answer {
                            decision,
                            all: true
                        }
                    ));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let result = job.join().unwrap();
            assert_eq!(asked.len(), if choice == Decision::Replace { 2 } else { 1 });
            if choice == Decision::Cancel {
                assert!(result.is_err() && progress.cancelled());
            } else {
                result.unwrap();
            }
        });
        if choice == Decision::Skip {
            assert_eq!(progress.stats().skipped, 2);
        }
        let replaced = choice == Decision::Replace;
        assert_eq!(
            progress.bytes().0,
            if replaced {
                payload.len() as u64 + 6
            } else {
                0
            }
        );
        assert_eq!(bytes(source, main), payload);
        assert_eq!(bytes(source, extra), b"second");
        assert_eq!(
            bytes(destination, main),
            if replaced { payload } else { b"old" }
        );
        assert_eq!(
            bytes(destination, extra),
            if replaced { &b"second"[..] } else { b"old" }
        );
        assert_eq!(destination.source.list(&destination.path).unwrap().len(), 2);
    }
    for folder in [source, destination] {
        folder
            .source
            .remove(&folder.path.join(extra), Kind::File)
            .unwrap();
    }
}

#[test]
fn ssh_channel_policy_is_independent_of_the_file_service() {
    let pty = channel_policy::pty().unwrap();
    assert!(pty.merge_extended && pty.input > 0 && pty.output > 0);
    assert!(matches!(
        channel_policy::exec(),
        Ok(channel_policy::Extended::Stderr)
    ));
    assert_eq!(channel_policy::signal_status(&russh::Sig::INT), Some(130));
    assert_eq!(
        channel_policy::signal_status(&russh::Sig::Custom("unknown".into())),
        None
    );
}

#[test]
fn each_service_can_be_used_when_the_other_is_disabled() {
    let temp = tempfile::tempdir().unwrap();
    let host = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let fingerprint = host.public_key().fingerprint(HashAlg::Sha256).to_string();
    let server = Arc::new(server::Config {
        keys: vec![host],
        auth_rejection_time: Duration::ZERO,
        ..Default::default()
    });
    for files_only in [true, false] {
        let options = Options {
            host: "127.0.0.1".into(),
            port: 2222,
            user: "user".into(),
            password: "example".into(),
            private_key: None,
            agent: None,
            challenges: None,
            trusted_fingerprint: Some(fingerprint.clone()),
        };
        let connection = connect_with(
            options,
            temp.path().join("known_hosts"),
            |config, handler| {
                let (socket, peer) = tokio::io::duplex(128 * 1024);
                let server = server.clone();
                tokio::spawn(async move {
                    let echo = Echo {
                        deny_pty: files_only,
                        deny_sftp: !files_only,
                        ..Default::default()
                    };
                    let session = server::run_stream(server, socket, echo).await.unwrap();
                    let _ = session.await;
                });
                client::connect_stream(config, handler.observe(peer), handler)
            },
        )
        .unwrap();
        let output = connection
            .execute("echo 'a b'", Duration::from_secs(5))
            .unwrap();
        assert_eq!(output.stdout, b"echo 'a b'");
        assert_eq!(output.stderr, b"warning");
        assert_eq!(output.status, 12);
        assert_eq!(
            connection
                .execute("signal", Duration::from_secs(5))
                .unwrap()
                .status,
            143
        );
        assert!(matches!(
            connection.execute("reject", Duration::from_secs(5)),
            Err(ConnectError::Rejected("exec"))
        ));
        if files_only {
            let files = connection.files().unwrap();
            assert_eq!(files.path, Path::new("/home/test"));
            assert!(matches!(
                connection.terminal(),
                Err(ConnectError::Rejected("PTY"))
            ));
            assert!(files.source.list(&files.path).unwrap().is_empty());
        } else {
            let terminal = connection.terminal().unwrap();
            assert!(matches!(
                connection.files(),
                Err(ConnectError::Rejected("SFTP"))
            ));
            terminal.send(b"independent".to_vec()).unwrap();
            let received = connection.runtime.block_on(async {
                tokio::time::timeout(Duration::from_secs(5), terminal.recv())
                    .await
                    .unwrap()
                    .unwrap()
            });
            assert_eq!(received, b"independent");
            terminal.send(b"signal\r".to_vec()).unwrap();
            connection.runtime.block_on(async {
                let receive = async {
                    assert_eq!(
                        terminal.recv().await.as_deref(),
                        Some(b"warning".as_slice())
                    );
                    assert!(terminal.recv().await.is_none());
                };
                tokio::time::timeout(Duration::from_secs(5), receive)
                    .await
                    .unwrap();
            });
            assert_eq!(itinavis_terminal::Session::exit_code(&terminal), Some(137));
            assert!(matches!(
                itinavis_terminal::Session::end_reason(&terminal),
                Some(SessionEnd::Signaled { signal, .. }) if signal == "KILL"
            ));

            let closed = connection.terminal().unwrap();
            let disconnected = connection.terminal().unwrap();
            for (term, command) in [(&closed, "close\r"), (&disconnected, "disconnect\r")] {
                term.send(command.as_bytes().to_vec()).unwrap();
                connection.runtime.block_on(async {
                    tokio::time::timeout(Duration::from_secs(5), async {
                        assert_eq!(
                            term.recv().await.as_deref(),
                            Some(b"last output".as_slice())
                        );
                        assert!(term.recv().await.is_none());
                    })
                    .await
                    .unwrap();
                });
                assert_eq!(itinavis_terminal::Session::exit_code(term), None);
            }
            // A later transport failure must not change an earlier channel result.
            assert_eq!(itinavis_terminal::Session::end_reason(&closed), None);
            assert_eq!(
                itinavis_terminal::Session::end_reason(&disconnected),
                Some(&SessionEnd::ServerDisconnected("maintenance".into()))
            );
            let server_event = itinavis_terminal::ConnectionEvent::ServerDisconnect(
                russh::Disconnect::ByApplication as u32,
            );
            for (term, expected) in [(&closed, false), (&disconnected, true)] {
                let log = itinavis_terminal::Session::connection_log(term).unwrap();
                assert!(log.last_reply_ms.is_some());
                assert_eq!(
                    log.events.iter().any(|(_, event)| *event == server_event),
                    expected
                );
            }
        }
    }
}

// A read-only tree served via READDIR and LSTAT. The files have no readable contents.
const MAP: [(&str, Option<u64>); 9] = [
    ("/map/A", None),
    ("/map/B", Some(400)),
    ("/map/A/x", Some(450)),
    ("/map/A/C", None),
    ("/map/A/C/x", Some(100)),
    ("/map/A/C/y", Some(50)),
    ("/map/A/C/zero", Some(0)),
    ("/map/.empty", None),
    ("/map/.dotfile", Some(0)),
];

fn check_size_map(folder: &Location) {
    use itinavis_analysis::{Analyzer, FolderSize, Report, Scan};
    let listing = folder.source.list(&folder.path).unwrap();
    assert_eq!(listing.len(), 4);
    for entry in listing {
        assert_eq!(
            entry.hidden,
            entry.path.ends_with(".empty") || entry.path.ends_with(".dotfile")
        );
        assert!(!entry.system);
    }
    let temp = tempfile::tempdir().unwrap();
    for (name, bytes) in MAP {
        let path = temp.path().join(name.strip_prefix("/map/").unwrap());
        match bytes {
            Some(size) => std::fs::File::create(path).unwrap().set_len(size).unwrap(),
            None => std::fs::create_dir(path).unwrap(),
        }
    }
    let local = Location {
        source: Arc::new(LocalFiles),
        path: temp.path().into(),
    };
    let tree = |report: &Report| {
        report
            .nodes
            .iter()
            .enumerate()
            .map(|(id, node)| {
                (
                    report.relative_path(id),
                    (node.kind, node.bytes, node.complete),
                )
            })
            .collect::<HashMap<_, _>>()
    };
    let native = FolderSize.breakdown(&local, &Scan::default()).unwrap();
    let remote = FolderSize.breakdown(folder, &Scan::default()).unwrap();
    assert_eq!(remote.progress, native.progress);
    assert_eq!(remote.progress.bytes, 1000);
    assert_eq!(remote.sizes, native.sizes);
    assert_eq!(tree(&remote), tree(&native));
}

struct Broken;
impl Read for Broken {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::ConnectionReset.into())
    }
}

#[derive(Default)]
struct Echo {
    nested: Option<Arc<server::Config>>,
    fail_io: Arc<AtomicBool>,
    deny_pty: bool,
    deny_sftp: bool,
    channels: HashMap<ChannelId, Channel<server::Msg>>,
    shells: HashSet<ChannelId>,
    initial_sizes: HashMap<ChannelId, String>,
}

impl server::Handler for Echo {
    type Error = russh::Error;
    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<server::Msg>,
        host: &str,
        port: u32,
        _: &str,
        _: u32,
        reply: ChannelOpenHandle,
        _: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        assert_eq!((host, port), ("private.example", 2222));
        let config = self.nested.clone().unwrap();
        reply.accept().await;
        tokio::spawn(async move {
            if let Ok(session) =
                server::run_stream(config, channel.into_stream(), Echo::default()).await
            {
                let _ = session.await;
            }
        });
        Ok(())
    }
    async fn auth_publickey(&mut self, user: &str, _: &PublicKey) -> Result<Auth, Self::Error> {
        Ok(if user == "user" {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }
    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _: &str,
        _: &str,
        response: Option<server::Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if let Some(mut response) = response {
            return Ok(
                if response.next().as_deref() == Some(b"example")
                    && response.next().as_deref() == Some(b"123456")
                {
                    Auth::Accept
                } else {
                    Auth::reject()
                },
            );
        }
        Ok(Auth::Partial {
            name: "Sign in".into(),
            instructions: "Two factors".into(),
            prompts: vec![("Password".into(), false), ("Code".into(), false)].into(),
        })
    }
    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if (user, password) == ("user", "example") {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<server::Msg>,
        reply: ChannelOpenHandle,
        _: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }
    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        assert_eq!(name, "sftp");
        if self.deny_sftp {
            return session.channel_failure(channel);
        }
        session.channel_success(channel)?;
        let files = self.channels.remove(&channel).unwrap().into_stream();
        russh_sftp::server::run(
            files,
            Memory {
                fail_io: self.fail_io.clone(),
                ..Default::default()
            },
        )
        .await;
        Ok(())
    }
    async fn pty_request(
        &mut self,
        id: ChannelId,
        term: &str,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &[(Pty, u32)],
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        if self.deny_pty {
            return session.channel_failure(id);
        }
        self.initial_sizes
            .insert(id, format!("{term} {cols}x{rows}"));
        session.channel_success(id)
    }
    async fn exec_request(
        &mut self,
        id: ChannelId,
        data: &[u8],
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        if data == b"reject" {
            return session.channel_failure(id);
        }
        session.channel_success(id)?;
        session.data(id, data.to_vec())?;
        session.extended_data(id, 1, "warning")?;
        session.eof(id)?;
        if data == b"signal" {
            session.exit_signal_request(id, russh::Sig::TERM, false, "", "")?;
        } else {
            session.exit_status_request(id, 12)?;
        }
        session.close(id)
    }
    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        self.shells.insert(id);
        session.channel_success(id)
    }
    async fn window_change_request(
        &mut self,
        id: ChannelId,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        session.data(id, format!("{cols}x{rows}"))
    }
    async fn data(
        &mut self,
        id: ChannelId,
        bytes: &[u8],
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        if self.shells.contains(&id) {
            if bytes == b"initial-size\r" {
                return session.data(id, self.initial_sizes[&id].clone());
            }
            if bytes == b"exit 23\r" {
                session.eof(id)?;
                session.exit_status_request(id, 23)?;
                return session.close(id);
            }
            if bytes == b"signal\r" {
                session.extended_data(id, 1, "warning")?;
                session.eof(id)?;
                session.exit_signal_request(id, russh::Sig::KILL, false, "", "")?;
                return session.close(id);
            }
            if bytes == b"close\r" {
                session.data(id, "last output")?;
                return session.close(id);
            }
            if bytes == b"disconnect\r" {
                session.data(id, "last output")?;
                return session.disconnect(russh::Disconnect::ByApplication, "maintenance", "en");
            }
            if bytes == b"drop-transport\r" {
                return Err(russh::Error::Disconnect);
            }
            session.data(id, bytes.to_vec())?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct Memory {
    fail_io: Arc<AtomicBool>,
    files: HashMap<String, Vec<u8>>,
    // Each OPENDIR has an independent cursor, including two opens of the
    // same path. A single shared EOF flag loses concurrent scan branches.
    directories: HashMap<String, String>,
}

#[tokio::test]
async fn overlapping_directory_reads_have_independent_cursors() {
    use russh_sftp::server::Handler;
    let mut fs = Memory::default();
    let first = fs.opendir(1, "/map".into()).await.unwrap().handle;
    let next = fs.opendir(2, "/map/A".into()).await.unwrap().handle;
    let again = fs.opendir(3, "/map".into()).await.unwrap().handle;
    assert_eq!(fs.readdir(4, first.clone()).await.unwrap().files.len(), 4);
    assert_eq!(fs.readdir(5, next).await.unwrap().files.len(), 2);
    assert!(matches!(fs.readdir(6, first).await, Err(StatusCode::Eof)));
    assert_eq!(fs.readdir(7, again).await.unwrap().files.len(), 4);
}

fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}

fn regular() -> FileAttributes {
    FileAttributes {
        permissions: Some(0o100600),
        ..Default::default()
    }
}

fn directory() -> FileAttributes {
    FileAttributes {
        permissions: Some(0o040700),
        ..Default::default()
    }
}

impl russh_sftp::server::Handler for Memory {
    type Error = StatusCode;
    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn realpath(&mut self, id: u32, _: String) -> Result<Name, StatusCode> {
        Ok(Name {
            id,
            files: vec![File::dummy("/home/test")],
        })
    }
    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, StatusCode> {
        let handle = format!("dir-{id}");
        self.directories.insert(handle.clone(), path);
        Ok(Handle { id, handle })
    }
    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, StatusCode> {
        let folder = self.directories.remove(&handle).ok_or(StatusCode::Eof)?;
        if folder.starts_with("/map") {
            let files: Vec<_> = MAP
                .iter()
                .filter_map(|(path, size)| {
                    let (parent, name) = path.rsplit_once('/')?;
                    let attrs = match size {
                        Some(bytes) => FileAttributes {
                            size: Some(*bytes),
                            ..regular()
                        },
                        None => directory(),
                    };
                    (parent == folder).then(|| File::new(name, attrs))
                })
                .collect();
            if files.is_empty() {
                return Err(StatusCode::Eof);
            }
            return Ok(Name { id, files });
        }
        if self.files.is_empty() {
            return Err(StatusCode::Eof);
        }
        let files = self
            .files
            .iter()
            .map(|(path, data)| {
                File::new(
                    path.rsplit('/').next().unwrap(),
                    FileAttributes {
                        size: Some(data.len() as u64),
                        ..regular()
                    },
                )
            })
            .collect();
        Ok(Name { id, files })
    }
    async fn open(
        &mut self,
        id: u32,
        handle: String,
        flags: OpenFlags,
        _: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        if flags.contains(OpenFlags::WRITE) {
            assert!(flags.contains(OpenFlags::CREATE | OpenFlags::EXCLUDE));
            self.files.insert(handle.clone(), Vec::new());
        }
        Ok(Handle { id, handle })
    }
    async fn close(&mut self, id: u32, handle: String) -> Result<Status, StatusCode> {
        self.directories.remove(&handle);
        Ok(ok(id))
    }
    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        if matches!(path.as_str(), "/map" | "/home/test" | "/home")
            || MAP.contains(&(path.as_str(), None))
        {
            return Ok(Attrs {
                id,
                attrs: directory(),
            });
        }
        let data = self.files.get(&path).ok_or(StatusCode::NoSuchFile)?;
        Ok(Attrs {
            id,
            attrs: FileAttributes {
                size: Some(data.len() as u64),
                ..regular()
            },
        })
    }
    async fn write(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, StatusCode> {
        let file = self.files.get_mut(&handle).unwrap();
        if offset > 0 && self.fail_io.swap(false, SeqCst) || file.len() as u64 != offset {
            return Err(StatusCode::Failure);
        }
        file.extend(data);
        Ok(ok(id))
    }
    async fn read(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        if offset > 0 && self.fail_io.swap(false, SeqCst) {
            return Err(StatusCode::Failure);
        }
        let data = &self.files[&handle];
        let start = offset as usize;
        if start >= data.len() {
            return Err(StatusCode::Eof);
        }
        Ok(Data {
            id,
            data: data[start..data.len().min(start + len as usize)].to_vec(),
        })
    }
    async fn rename(&mut self, id: u32, from: String, to: String) -> Result<Status, StatusCode> {
        if self.files.contains_key(&to) {
            return Err(StatusCode::Failure);
        }
        let data = self.files.remove(&from).ok_or(StatusCode::NoSuchFile)?;
        self.files.insert(to, data);
        Ok(ok(id))
    }
    async fn remove(&mut self, id: u32, path: String) -> Result<Status, StatusCode> {
        self.files.remove(&path).unwrap();
        Ok(ok(id))
    }
}
