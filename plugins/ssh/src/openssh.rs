//! Live checks for the disposable loopback fixture in testing/docker.
use super::{
    Answer, AuthMethod, Connection, Guide, LoginEvent, Options, Prompt, Stage, client, connect_with,
};
use itinavis_files::{Kind, Location};
use itinavis_terminal::{Emulation, Session, SessionEnd};
use std::io::{self, Read};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn fixture() -> (PathBuf, Options) {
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
    (workspace, options)
}

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 to create an isolated server and known_hosts"]
fn live_openssh() {
    let (workspace, options) = fixture();
    check_forwarding(&options);
    let connection = login_with_prompt(options.clone());
    let home = connection.files().unwrap();
    let folder = home.at(home
        .path
        .join(format!("itinavis-test-{:032x}", rand::random::<u128>())));
    home.source.create_dir(&folder.path).unwrap();
    check_sftp(&folder);
    check_session_copy(&folder, &options);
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

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 with a disposable GNU find server"]
fn live_openssh_tree() {
    let (_, options) = fixture();
    let connection = login_with_prompt(options);
    let home = connection.files().unwrap();
    let source = &home.source;
    // Create the names through SFTP, where they are literal. A shell that
    // expanded $HOME or evaluated the substitution would find no such root.
    let root = home.path.join(format!(
        "tree-{:032x} ' $HOME; $(printf other)",
        rand::random::<u128>()
    ));
    let child = root.join("файлы");
    let empty = child.join("empty");
    let file = child.join("data with spaces");
    for path in [&root, &child, &empty] {
        source.create_dir(path).unwrap();
    }
    source.write_new(&file, &mut &b"bytes"[..]).unwrap();

    let polls = std::cell::Cell::new(0);
    let result = source.flat_tree(&root, &|| {
        polls.set(polls.get() + 1);
        if polls.get() >= 3 {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    let mut progress = Vec::new();
    let tree = source
        .flat_tree_observed(&root, &|| Ok(()), &mut |update| progress.push(update))
        .unwrap()
        .expect("GNU find should supply the complete tree without SFTP fallback");
    let branch = progress.last().unwrap();
    assert_eq!(branch.name, "файлы");
    assert_eq!((branch.bytes, branch.files, branch.folders), (5, 1, 2));
    assert!(branch.complete);
    assert_eq!(tree.len(), 3);
    assert_eq!(tree[&root].len(), 1);
    assert_eq!(tree[&root][0].path, child);
    assert_eq!(tree[&root][0].kind, Kind::Folder);
    assert_eq!(tree[&child].len(), 2);
    assert!(tree[&empty].is_empty());
    let item = tree[&child].iter().find(|e| e.path == file).unwrap();
    assert_eq!(item.kind, Kind::File);
    assert_eq!(item.size, Some(5));
    assert!(item.metadata.modified.is_some());
    // The stdin protocol deliberately declines a multi-line root. Scan the
    // same metadata through both routes on the same connection.
    use itinavis_analysis::{Analyzer, FolderSize, Scan, ScanMethod};
    let quick = FolderSize
        .analyze(&home.at(root.clone()), &Scan::default())
        .unwrap();
    assert_eq!(quick.method, ScanMethod::SshDu);
    assert!(quick.nodes.is_empty());
    let start = std::time::Instant::now();
    let fast = FolderSize
        .breakdown(&home.at(root.clone()), &Scan::default())
        .unwrap();
    let fast_elapsed = start.elapsed();
    let fallback = home.path.join("ordinary\nsftp");
    source.rename_new(&root, &fallback).unwrap();
    assert!(source.flat_tree(&fallback, &|| Ok(())).unwrap().is_none());
    let start = std::time::Instant::now();
    let plain = FolderSize
        .breakdown(&home.at(fallback.clone()), &Scan::default())
        .unwrap();
    eprintln!(
        "Tree via SSH: {fast_elapsed:?}, SFTP: {:?}",
        start.elapsed()
    );
    assert_eq!(quick.progress, fast.progress);
    assert_eq!(fast.method, ScanMethod::SshFind);
    assert_eq!(plain.method, ScanMethod::Sftp);
    assert_eq!(
        plain.notes.find,
        Some(itinavis_files::ScanFailure::InvalidPath)
    );
    let total = FolderSize
        .analyze(&home.at(fallback.clone()), &Scan::default())
        .unwrap();
    assert_eq!(total.notes.du, plain.notes.find);
    assert_eq!(total.notes.find, plain.notes.find);
    assert_eq!(plain.progress, fast.progress);
    assert_eq!(plain.sizes, fast.sizes);
    assert_eq!(plain.progress.bytes, 5);
    assert_eq!(plain.progress.folders, 3);
    source.rename_new(&fallback, &root).unwrap();
    source.remove(&file, Kind::File).unwrap();
    for path in [&empty, &child, &root] {
        source.remove(path, Kind::Folder).unwrap();
    }
}

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 -WithSudo with the disposable server only"]
fn live_sudo_sftp() {
    let (_, options) = fixture();
    let policy = std::env::var("ITINAVIS_TEST_SFTP_SUDO").unwrap();
    assert!(matches!(policy.as_str(), "denied" | "allowed" | "password"));
    let password = zeroize::Zeroizing::new(options.password.clone());
    let connection = login_with_prompt(options);
    let ordinary = connection.files().unwrap();
    let protected = Path::new("/var/lib/itinavis-sftp-fixture");
    assert!(!ordinary.source.is_elevated());
    assert!(ordinary.source.list(protected).is_err());
    if policy == "denied" {
        assert!(matches!(
            connection.sudo_files(),
            Err(super::ConnectError::SudoUnavailable)
        ));
        assert!(ordinary.source.list(&ordinary.path).is_ok());
        eprintln!("Verified denial without a password prompt or fallback");
        return;
    }

    let privileged = if policy == "password" {
        let ask = || match connection.request_sudo_files().unwrap() {
            super::SudoAccess::Password(answer) => answer,
            super::SudoAccess::Ready(_) => panic!("missing sudo password challenge"),
        };
        drop(ask());
        assert!(ordinary.source.list(&ordinary.path).is_ok());
        assert!(matches!(
            ask()("wrong"),
            Err(super::ConnectError::SudoDenied)
        ));
        assert!(ordinary.source.list(protected).is_err());
        let privileged = ask()(&password).unwrap();
        assert!(connection.sudo_files().is_err());
        eprintln!(
            "Verified cancellation, refusal, password authentication and isolated sudo scope"
        );
        privileged
    } else {
        match connection.request_sudo_files().unwrap() {
            super::SudoAccess::Ready(folder) => folder,
            super::SudoAccess::Password(_) => panic!("unexpected sudo password challenge"),
        }
    };
    assert!(privileged.source.is_elevated());
    assert!(privileged.source.list(protected).unwrap().is_empty());
    let probe = protected.join("probe");
    privileged
        .source
        .write_new(&probe, &mut &b"fixture"[..])
        .unwrap();
    let info = privileged.source.transfer_info(&probe).unwrap().unwrap();
    assert_eq!(info.metadata.uid, Some(0));
    assert!(ordinary.source.open(&probe).is_err());
    let second = connection.files().unwrap();
    assert!(!second.source.is_elevated());
    assert!(second.source.open(&probe).is_err());
    privileged.source.remove(&probe, Kind::File).unwrap();
    eprintln!(
        "Verified one authorized SFTP channel, independent ordinary channels and root-owned fixture data"
    );
}

fn check_forwarding(options: &Options) {
    use super::{ConnectError, PortForward, Transport};
    use std::{io::Write, net::TcpListener, time::Instant};

    // Send through both directions on one SSH transport. Only the disposable
    // container's loopback interface sees the intermediate port.
    let target = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    target.set_nonblocking(true).unwrap();
    let target_port = target.local_addr().unwrap().port();
    let local_port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let local = PortForward {
        enabled: true,
        remote: false,
        dynamic: false,
        listen_port: local_port,
        host: "127.0.0.1".into(),
        port: 24073,
    };
    let remote = PortForward {
        remote: true,
        listen_port: local.port,
        port: target_port,
        ..local.clone()
    };
    let occupied = PortForward {
        listen_port: target_port,
        ..local.clone()
    };
    let open = |forwards: &[PortForward]| {
        Connection::open_with_transport(
            options.clone(),
            None,
            None,
            Transport {
                forwards,
                keepalive_secs: Some(0),
                connect_timeout_secs: Some(5),
                nodelay: Some(false),
                keepalive_max: Some(2),
                address_family: Some(4),
                compression: Some(true),
            },
        )
    };
    assert!(matches!(
        open(&[local.clone(), occupied.clone()]),
        Err(ConnectError::LocalForward(p)) if p == target_port
    ));
    let dynamic_port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let ssh = open(&[
        PortForward {
            enabled: true,
            dynamic: true,
            listen_port: dynamic_port,
            ..Default::default()
        },
        local,
        remote,
        PortForward {
            enabled: false,
            ..occupied
        },
    ])
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    for (port, data) in [
        (local_port, b"ping"),
        (local_port, b"pong"),
        (dynamic_port, b"test"),
    ] {
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        if port == dynamic_port {
            client
                .write_all(&[5, 1, 0, 5, 1, 0, 1, 127, 0, 0, 1])
                .unwrap();
            client.write_all(&24073u16.to_be_bytes()).unwrap();
            let mut reply = [0; 12];
            client.read_exact(&mut reply).unwrap();
            assert_eq!(&reply[..4], &[5, 0, 5, 0]);
        }
        client.write_all(data).unwrap();
        let mut receiver = loop {
            match target.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("forwarded connection did not reach the fixture: {e}"),
            }
        };
        // Accepted sockets can inherit the listener's nonblocking mode on macOS.
        // Use the read timeout below while the first forwarded packet arrives.
        receiver.set_nonblocking(false).unwrap();
        receiver
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut bytes = [0; 4];
        receiver.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, data);
        receiver.write_all(b"echo").unwrap();
        client.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"echo");
    }

    // End the transport while another channel still holds the runtime.
    let _files = ssh.files().unwrap();
    ssh.runtime
        .block_on(
            ssh.ssh
                .disconnect(russh::Disconnect::ByApplication, "done", ""),
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ssh.is_closed() {
        assert!(Instant::now() < deadline, "SSH transport did not close");
        std::thread::sleep(Duration::from_millis(10));
    }
    for port in [local_port, dynamic_port] {
        while TcpStream::connect_timeout(
            &(Ipv4Addr::LOCALHOST, port).into(),
            Duration::from_millis(100),
        )
        .is_ok()
        {
            assert!(
                Instant::now() < deadline,
                "local port still listening after disconnect"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    eprintln!(
        "Verified local, remote and SOCKS5 forwarding, occupied port, disabled rule and disconnect cleanup"
    );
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

fn remote(location: &Location) -> &super::files::Remote {
    (location.source.as_ref() as &dyn std::any::Any)
        .downcast_ref::<super::files::Remote>()
        .unwrap()
}

fn check_session_copy(source: &Location, options: &Options) {
    use itinavis_files::{CopyProgress, copy_items};
    use std::sync::atomic::Ordering::Relaxed;
    let other = Connection::open(options.clone()).unwrap();
    let dest = other.files().unwrap().at(source.path.join("target"));
    let peer = remote(&dest);
    assert!(!std::sync::Arc::ptr_eq(
        &remote(source).connection.ssh,
        &peer.connection.ssh
    ));
    dest.source.create_dir(&dest.path).unwrap();
    let name = "данные ' ; $name.bin";
    let original = source.path.join(name);
    let target = dest.path.join(name);
    let bytes = (0..=255u8)
        .cycle()
        .take(2 * 1024 * 1024 + 19)
        .collect::<Vec<_>>();
    source
        .source
        .write_new(&original, &mut bytes.as_slice())
        .unwrap();
    let entry = source.source.transfer_info(&original).unwrap().unwrap();
    let progress = CopyProgress::default();
    copy_items(source, vec![entry.clone()], &dest, &progress).unwrap();
    assert_eq!(
        peer.copier.completed.load(Relaxed),
        1,
        "expected OpenSSH copy-data, not the streaming fallback"
    );
    let len = bytes.len() as u64;
    assert_eq!(progress.bytes(), (len, Some(len)));
    assert_eq!(progress.completed(), (1, 0));
    let mut actual = Vec::new();
    dest.source
        .open(&target)
        .unwrap()
        .read_to_end(&mut actual)
        .unwrap();
    assert!(actual == bytes);
    let input = source.at(original.clone());
    assert_eq!(
        input.copy_into(&dest).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    // Replacement still goes through the normal approval and staging logic.
    let expected = dest.source.transfer_info(&target).unwrap().unwrap();
    let transfer = itinavis_files::transfer::Manifest::scan(
        source.clone(),
        vec![entry],
        &CopyProgress::default(),
    )
    .unwrap();
    transfer
        .replace_matching(
            &dest,
            &expected,
            None,
            &itinavis_files::transfer::Options {
                collision: itinavis_files::transfer::Collision::Fail,
                preserve_time: true,
                ..Default::default()
            },
            &CopyProgress::default(),
        )
        .unwrap();
    assert_eq!(peer.copier.completed.load(Relaxed), 2);
    dest.source.remove(&target, Kind::File).unwrap();

    // Duplicating a tab reuses the same FileSource. It must take the same
    // server-side route as a second independent login.
    let shared = source.at(dest.path.clone());
    let count = remote(source).copier.completed.load(Relaxed);
    let progress = CopyProgress::default();
    transfer
        .execute(
            itinavis_files::transfer::Action::Copy,
            Some(&shared),
            &itinavis_files::transfer::Options::default(),
            &progress,
        )
        .unwrap();
    assert_eq!(remote(source).copier.completed.load(Relaxed), count + 1);
    assert_eq!(progress.bytes(), (len, Some(len)));
    assert_eq!(progress.completed(), (1, 0));
    for path in [&target, &original] {
        actual.clear();
        source
            .source
            .open(path)
            .unwrap()
            .read_to_end(&mut actual)
            .unwrap();
        assert!(actual == bytes);
    }
    dest.source.remove(&target, Kind::File).unwrap();
    eprintln!(
        "Verified copy-data through two tabs on a shared connection, progress and both multi-block files"
    );

    let mut stopped_at = 0;
    let cancelled =
        dest.source
            .copy_from_session(source.source.as_ref(), &original, &target, &mut |delta| {
                stopped_at += delta;
                if delta > 0 {
                    Err(io::ErrorKind::ConnectionAborted.into())
                } else {
                    Ok(())
                }
            });
    assert_eq!(
        cancelled.unwrap_err().kind(),
        io::ErrorKind::ConnectionAborted
    );
    assert!(stopped_at > 0 && stopped_at < len);
    assert!(dest.source.list(&dest.path).unwrap().is_empty());

    // SFTP paths must stay literal. Never publish through a link or use
    // the contents of a linked file as an implicit source.
    let link = source.path.join("shortcut");
    let wire_link = link.to_str().unwrap().replace('\\', "/");
    peer.runtime
        .block_on(peer.sftp.raw.symlink(name, &wire_link))
        .unwrap();
    assert!(source.source.is_link(&link).unwrap());
    assert_eq!(
        dest.source
            .copy_from_session(source.source.as_ref(), &link, &target, &mut |_| Ok(()))
            .unwrap_err()
            .kind(),
        io::ErrorKind::Unsupported
    );
    assert_eq!(
        dest.source
            .copy_from_session(source.source.as_ref(), &original, &link, &mut |_| Ok(()))
            .unwrap_err()
            .kind(),
        io::ErrorKind::AlreadyExists
    );
    peer.runtime
        .block_on(peer.sftp.raw.remove(&wire_link))
        .unwrap();
    check_session_scope(&other, source, &original, &target);
    check_session_tree(source, &dest);

    // Simulate a server without the extension on an independent SFTP tab.
    let fallback = other.files().unwrap().at(dest.path.clone());
    remote(&fallback).copier.without_extension();
    input.copy_into(&fallback).unwrap();
    assert_eq!(remote(&fallback).copier.completed.load(Relaxed), 0);
    actual.clear();
    dest.source
        .open(&target)
        .unwrap()
        .read_to_end(&mut actual)
        .unwrap();
    assert!(actual == bytes);
    dest.source.remove(&target, Kind::File).unwrap();
    source.source.remove(&original, Kind::File).unwrap();
    dest.source.remove(&dest.path, Kind::Folder).unwrap();
    eprintln!(
        "Verified OpenSSH copy-data between independent logins, progress, cancellation, collision and streaming fallback"
    );
}

fn check_session_tree(source: &Location, dest: &Location) {
    use itinavis_files::{
        CopyProgress,
        transfer::{Action, Collision, Manifest, Options},
    };
    use std::sync::atomic::Ordering::Relaxed;
    let src = &source.source;
    let tree = source.path.join("снимок ' 01");
    let inside = tree.join("a b.txt");
    let empty = source.path.join("zero");
    src.create_dir(&tree).unwrap();
    src.write_new(&inside, &mut b"kept".as_slice()).unwrap();
    src.write_new(&empty, &mut io::empty()).unwrap();
    let manifest = |paths: &[&Path]| {
        Manifest::scan(
            source.clone(),
            paths
                .iter()
                .map(|p| src.transfer_info(p).unwrap().unwrap())
                .collect(),
            &CopyProgress::default(),
        )
        .unwrap()
    };
    let copy = |plan: &Manifest, target: &Location, collision, verify| {
        plan.execute(
            Action::Copy,
            Some(target),
            &Options {
                collision,
                verify,
                ..Default::default()
            },
            &CopyProgress::default(),
        )
    };
    let one = manifest(&[&empty]);
    let many = manifest(&[&tree, &empty]);
    let before = remote(dest).copier.completed.load(Relaxed);
    copy(&many, dest, Collision::Fail, true).unwrap();
    assert_eq!(remote(dest).copier.completed.load(Relaxed), before + 2);
    let copied_tree = dest.path.join(tree.file_name().unwrap());
    let copied_file = copied_tree.join("a b.txt");
    let copied_empty = dest.path.join("zero");
    assert_eq!(
        dest.source
            .transfer_info(&copied_empty)
            .unwrap()
            .unwrap()
            .size,
        Some(0)
    );
    let contents = |location: &Location, path: &Path| {
        let mut data = Vec::new();
        location
            .source
            .open(path)
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        data
    };
    assert_eq!(contents(dest, &copied_file), b"kept");
    assert_eq!(contents(source, &inside), b"kept");
    copy(&one, dest, Collision::Skip, false).unwrap();
    assert_eq!(remote(dest).copier.completed.load(Relaxed), before + 2);
    copy(&one, dest, Collision::KeepBoth, false).unwrap();
    assert_eq!(remote(dest).copier.completed.load(Relaxed), before + 3);
    let files = dest.source.list(&dest.path).unwrap();
    assert_eq!(files.len(), 3);
    for file in files.iter().filter(|e| e.kind == Kind::File) {
        assert_eq!(file.size, Some(0));
        dest.source.remove(&file.path, Kind::File).unwrap();
    }
    let same = source.at(dest.path.clone());
    let count = remote(source).copier.completed.load(Relaxed);
    copy(&one, &same, Collision::Fail, false).unwrap();
    assert_eq!(remote(source).copier.completed.load(Relaxed), count + 1);
    assert!(copy(&one, source, Collision::Fail, false).is_err());
    assert!(
        copy(
            &manifest(&[&tree]),
            &dest.at(tree.clone()),
            Collision::Fail,
            false
        )
        .is_err()
    );
    assert_eq!(contents(source, &inside), b"kept");
    for (loc, file) in [
        (source, &inside),
        (source, &empty),
        (dest, &copied_file),
        (dest, &copied_empty),
    ] {
        loc.source.remove(file, Kind::File).unwrap();
    }
    src.remove(&tree, Kind::Folder).unwrap();
    dest.source.remove(&copied_tree, Kind::Folder).unwrap();
    eprintln!(
        "Verified copy-data for shared and independent connections, recursive multi-selection, empty files, verification, skip, keep both and self-copy prevention"
    );
}

fn check_session_scope(connection: &Connection, source: &Location, original: &Path, target: &Path) {
    use itinavis_files::FileSource;
    use std::sync::Arc;
    let mut tab = connection.files().unwrap();
    let view = (Arc::get_mut(&mut tab.source).unwrap() as &mut dyn std::any::Any)
        .downcast_mut::<super::files::Remote>()
        .unwrap();
    for changed in 0..7 {
        view.connection = connection.clone();
        match changed {
            0 => view.connection.login.push('x'),
            1 => view.connection.endpoint.1 = 0,
            2 => view.connection.endpoint.0 = "other.invalid".into(),
            3 => view.connection.verified_host = None,
            4 => view.connection.verified_host = Some("different".into()),
            5 => view.connection.via = Some(Arc::new(connection.clone())),
            _ => view.elevated = true,
        }
        assert!(
            !view
                .copy_from_session(source.source.as_ref(), original, target, &mut |_| panic!(
                    "mismatched sessions must not delegate"
                ))
                .unwrap()
        );
    }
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
            client::connect_stream(config, handler.observe(wire), handler).await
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
    assert_eq!(pty.end_reason(), Some(&SessionEnd::Exited(23)));
    eprintln!("OpenSSH PTY TERM, 117x37 resize, shell input and exit status verified");
}

#[test]
#[ignore = "Use testing/docker/Test-OpenSSH.ps1 with a disposable loopback server"]
fn live_pty_interruption() {
    let (workspace, options) = fixture();
    let (connection, control) = interruptible(options, &workspace.join("known_hosts"));
    check_pty(&connection);
    let pty = connection.terminal().unwrap();
    pty.send(b"printf 'last-%s' output\r".to_vec()).unwrap();
    connection.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut output = Vec::new();
            let mut interrupted = false;
            while let Some(bytes) = pty.recv().await {
                output.extend(bytes);
                assert!(output.len() < 64 * 1024);
                if !interrupted && String::from_utf8_lossy(&output).contains("last-output") {
                    control.shutdown(Shutdown::Both).unwrap();
                    interrupted = true;
                }
            }
            assert!(interrupted);
            assert_eq!(pty.exit_code(), None);
            assert!(matches!(
                pty.end_reason(),
                Some(SessionEnd::ConnectionClosed | SessionEnd::Network { .. })
            ));
        })
        .await
        .unwrap()
    });
}
