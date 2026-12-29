//! Run only against the disposable loopback fixture in Test-OpenSSH.ps1.
use super::*;
use itinavis_terminal::{Session, SessionEnd};
use std::{env, io::Read};
mod keepalive;

fn fixture() -> Options {
    let path = PathBuf::from(env::var_os("ITINAVIS_WORKSPACE").unwrap());
    assert!(path.join("known_hosts").is_file());
    itinavis_config::set_workspace(path).unwrap();
    let host = env::var("ITINAVIS_TEST_SSH_HOST").unwrap();
    assert_eq!(host, "127.0.0.1");
    Options {
        host,
        port: env::var("ITINAVIS_TEST_SSH_PORT").unwrap().parse().unwrap(),
        user: env::var("ITINAVIS_TEST_SSH_USER").unwrap(),
        password: env::var("ITINAVIS_TEST_SSH_PASSWORD").unwrap(),
        private_key: None,
        agent: None,
        challenges: None,
        trusted_fingerprint: None,
    }
}

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1"]
fn roundtrip() {
    let mut options = fixture();
    let pass = Zeroizing::new(std::mem::take(&mut options.password));
    let (events, rx) = async_channel::unbounded();
    let guide = Guide {
        managed: Vec::new(),
        method: AuthMethod::Password,
        host: options.host.clone(),
        keys: Vec::new(),
        preferred: None,
        events,
    };
    let login = std::thread::spawn(move || Connection::open_guided(options, None, Some(guide)));
    let mut accepted = false;
    while let Ok(event) = rx.recv_blocking() {
        match event {
            LoginEvent::Prompt(Prompt::Password { .. }, response) => {
                assert!(response.send_blocking(Answer::Secret(pass.clone())).is_ok())
            }
            LoginEvent::Prompt(..) => panic!("unexpected prompt on pinned server"),
            LoginEvent::Accepted(..) => accepted = true,
            _ => {}
        }
    }
    let ssh = login.join().unwrap().unwrap();
    assert!(accepted && !ssh.is_closed());
    let result = ssh
        .execute("printf Itinavis", Duration::from_secs(5))
        .unwrap();
    assert_eq!(result.stdout, b"Itinavis");
    assert_eq!(result.status, 0);
    assert_eq!(terminal_exit(&ssh, "exit 7"), SessionEnd::Exited(7));
    assert!(matches!(
        terminal_exit(&ssh, "kill -KILL $$"),
        SessionEnd::Signaled { signal, .. } if signal == "KILL"
    ));
    let src = ssh.files().unwrap();
    let dst = ssh.files().unwrap();
    drop(ssh);
    check_text_search(&src);
    check_editor_save(&src, &src);
    let name = src.path.join("sdk-проба.bin");
    let other = dst.path.join("sdk-copy.bin");
    let bytes = (0..=255u8)
        .cycle()
        .take(2 * 1024 * 1024 + 57)
        .collect::<Vec<_>>();
    src.source.write_new(&name, &mut bytes.as_slice()).unwrap();
    let mut progress = 0;
    assert!(
        dst.source
            .copy_from_session(src.source.as_ref(), &name, &other, &mut |n| {
                progress += n;
                Ok(())
            })
            .unwrap()
    );
    assert_eq!(progress, bytes.len() as u64);
    let mut received = Vec::new();
    dst.source
        .open(&other)
        .unwrap()
        .read_to_end(&mut received)
        .unwrap();
    assert!(received == bytes);
    dst.source
        .remove(&other, itinavis_files::Kind::File)
        .unwrap();
    src.source
        .remove(&name, itinavis_files::Kind::File)
        .unwrap();
}

// Exercise the installed provider and the host's blocking READ pump together.
fn terminal_exit(ssh: &Connection, finish: &str) -> SessionEnd {
    let terminal = ssh
        .terminal_with_size(Emulation::default(), 80, 24)
        .unwrap();
    terminal
        .send(format!("printf 'final-%s' output; {finish}\r").into_bytes())
        .unwrap();
    let output = terminal.output();
    let start = std::time::Instant::now();
    let mut bytes = Vec::new();
    loop {
        assert!(start.elapsed() < Duration::from_secs(10));
        match output.try_recv() {
            Ok(data) => bytes.extend(data),
            Err(async_channel::TryRecvError::Closed) => break,
            Err(async_channel::TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    assert!(String::from_utf8_lossy(&bytes).contains("final-output"));
    terminal.end_reason().unwrap().clone()
}

// Exercise the exact editor flow through both SDK handles and the installed
// SFTP provider, including a mixed-separator path on a Windows client.
fn check_editor_save(folder: &Location, editor: &Location) {
    use itinavis_files::{Kind, document::Document};
    let source = &folder.source;
    let root = folder.path.join("editor тест");
    let nested = root.join("dynamic");
    source.create_dir(&root).unwrap();
    source.create_dir(&nested).unwrap();
    let path = nested.join("sd_valkey.yml");
    let initial = "targets:\r\n  - localhost\r\n";
    source.write_new(&path, &mut initial.as_bytes()).unwrap();
    let info = || source.transfer_info(&path).unwrap().unwrap().metadata;
    let mut before = info();
    before.permissions = Some(0o640);
    source.set_file_info(&path, &before, false, true).unwrap();
    let original = Document::open(editor.at(path.clone())).unwrap();
    let saved = original.save("targets:\n  - новый\n", None).unwrap();
    assert_eq!(saved.body(), "targets:\n  - новый\n");
    let mut raw = String::new();
    source
        .open(&path)
        .unwrap()
        .read_to_string(&mut raw)
        .unwrap();
    assert_eq!(raw, "targets:\r\n  - новый\r\n");
    assert_eq!(info().permissions, before.permissions);
    assert_eq!(info().uid, before.uid);
    assert_eq!(info().gid, before.gid);
    assert!(
        matches!(original.save("stale", None), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists)
    );
    let saved = saved.save("second\n", None).unwrap();
    assert_eq!(saved.body(), "second\n");
    let reopened = Document::open(folder.at(path.clone())).unwrap();
    assert_eq!(reopened.body(), "second\n");
    assert_eq!(source.list(&nested).unwrap().len(), 1);
    source.remove(&path, Kind::File).unwrap();
    source.remove(&nested, Kind::Folder).unwrap();
    source.remove(&root, Kind::Folder).unwrap();
}

fn check_text_search(folder: &itinavis_files::Location) {
    use itinavis_files::Kind;
    let root = folder.path.join("search ' $HOME; $(printf literal)");
    let source = &folder.source;
    source.create_dir(&root).unwrap();
    let paths = ["one", "два", "utf16", "K", "empty\nline"].map(|name| root.join(name));
    let content: [&[u8]; 5] = [
        b"data\0HELLO WORLD -e $(printf shell) .* ",
        "Поиск".as_bytes(),
        b"\xff\xfeH\0i\0",
        "K".as_bytes(),
        b"hello world",
    ];
    for (path, mut bytes) in paths.iter().zip(content) {
        source.write_new(path, &mut bytes).unwrap();
    }
    let nested = root.join("sub");
    let leaf = nested.join("child");
    source.create_dir(&nested).unwrap();
    source.create_dir(&leaf).unwrap();
    let shallow = source
        .probe_tree(&root.join(""), Some(1), &|| Ok(()), None)
        .unwrap()
        .unwrap();
    assert!(shallow[&nested].is_empty());
    assert!(
        shallow[&root]
            .iter()
            .all(|e| e.metadata.permissions.is_some()
                && e.metadata.uid.is_some()
                && e.metadata.gid.is_some())
    );
    let deep = source
        .probe_tree(&root, None, &|| Ok(()), None)
        .unwrap()
        .unwrap();
    assert_eq!(deep[&nested][0].path, leaf);
    // The test login owns this disposable subtree. Verify that real stderr
    // survives both plugin boundaries as a code without leaking server text.
    let mut info = source.transfer_info(&nested).unwrap().unwrap().metadata;
    let original = info.permissions;
    info.permissions = Some(0);
    source.set_file_info(&nested, &info, false, true).unwrap();
    let denied = source.probe_tree(&root, None, &|| Ok(()), None);
    let denied_size = source.probe_du(&root, &|| Ok(()));
    info.permissions = original;
    source.set_file_info(&nested, &info, false, true).unwrap();
    assert_eq!(
        denied.unwrap().unwrap_err(),
        itinavis_files::ScanFailure::Permission
    );
    assert_eq!(
        denied_size.unwrap().unwrap_err(),
        itinavis_files::ScanFailure::Permission
    );
    source.remove(&leaf, Kind::Folder).unwrap();
    source.remove(&nested, Kind::Folder).unwrap();

    let multiline = root.join("not\none line");
    source.create_dir(&multiline).unwrap();
    assert_eq!(
        source
            .probe_tree(&multiline, None, &|| Ok(()), None)
            .unwrap()
            .unwrap_err(),
        itinavis_files::ScanFailure::InvalidPath
    );
    assert_eq!(
        source
            .probe_du(&multiline, &|| Ok(()))
            .unwrap()
            .unwrap_err(),
        itinavis_files::ScanFailure::InvalidPath
    );
    source.remove(&multiline, Kind::Folder).unwrap();

    let summary = source
        .probe_du(&root.join(""), &|| Ok(()))
        .unwrap()
        .expect("GNU du");
    assert_eq!(summary.files, paths.len() as u64);
    assert_eq!(summary.folders, 1);
    assert_eq!(
        summary.bytes,
        content.iter().map(|bytes| bytes.len() as u64).sum::<u64>()
    );
    let inventory = source
        .flat_tree(&root, &|| Ok(()))
        .unwrap()
        .expect("GNU find");
    assert_eq!(inventory[&root].len(), paths.len());
    let search = |text, case| {
        source
            .probe_text(&root, &paths, text, case, &|| Ok(()))
            .unwrap()
            .expect("grep")
    };
    let hits = search("hello world", false);
    assert!(hits[&paths[0]]);
    assert!(!hits[&paths[1]]);
    assert!(!hits.contains_key(&paths[2]));
    assert!(!hits.contains_key(&paths[4]));
    assert!(!search("hello world", true)[&paths[0]]);
    assert!(search("-e $(printf shell) .* ", true)[&paths[0]]);
    assert!(search("Поиск", true)[&paths[1]]);
    assert!(!search("поиск", false).contains_key(&paths[1]));
    assert!(!search("k", false).contains_key(&paths[3]));
    let interrupted = source
        .search_text(&root, &paths, "x", false, &|| {
            Err(std::io::ErrorKind::Interrupted.into())
        })
        .unwrap_err();
    assert_eq!(interrupted.kind(), std::io::ErrorKind::Interrupted);
    for path in &paths {
        source.remove(path, Kind::File).unwrap();
    }
    source.remove(&root, Kind::Folder).unwrap();
}

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 -WithSudo"]
fn sudo() {
    let options = fixture();
    let pass = Zeroizing::new(options.password.clone());
    let ssh = Connection::open(options).unwrap();
    let ordinary = ssh.files().unwrap();
    let path = Path::new("/var/lib/itinavis-sftp-fixture");
    let elevated = match (
        env::var("ITINAVIS_TEST_SFTP_SUDO").unwrap().as_str(),
        ssh.request_sudo_files(),
    ) {
        // sudo may ask for authentication before disclosing its policy.
        // Neither immediate refusal nor a challenge may yield a root handle.
        ("denied", result) => {
            match result {
                Err(ConnectError::SudoUnavailable) => {}
                Ok(SudoAccess::Password(prompt)) => {
                    assert!(matches!(prompt(&pass), Err(ConnectError::SudoDenied)));
                }
                Err(e) => panic!("unexpected denial error: {e:?}"),
                Ok(SudoAccess::Ready(_)) => panic!("access without authorization"),
            }
            assert!(!ordinary.source.is_elevated());
            assert!(ordinary.source.list(path).is_err());
            return;
        }
        ("allowed", Ok(SudoAccess::Ready(files))) => files,
        ("password", Ok(SudoAccess::Password(prompt))) => {
            assert!(matches!(prompt("wrong"), Err(ConnectError::SudoDenied)));
            assert!(ordinary.source.list(path).is_err());
            let SudoAccess::Password(retry) = ssh.request_sudo_files().unwrap() else {
                panic!("unexpected privileged access after refused answer")
            };
            retry(&pass).unwrap()
        }
        (policy, Err(e)) => panic!("unexpected error under {policy}: {e:?}"),
        (policy, Ok(_)) => panic!("unexpected SSH response under {policy}"),
    };
    assert!(elevated.source.is_elevated());
    assert!(elevated.source.list(path).is_ok());
    check_editor_save(&elevated.at(path.to_owned()), &elevated);
    check_editor_save(&ordinary, &elevated);
    assert!(!ordinary.source.is_elevated());
    assert!(ordinary.source.list(path).is_err());
}
