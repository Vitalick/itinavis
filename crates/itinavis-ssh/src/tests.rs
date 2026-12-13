use super::*;
use std::{collections::HashMap, io::Read};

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
        trusted_fingerprint: None,
    };
    assert!(matches!(connect(options), Err(ConnectError::Io(_))));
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
    let attempt = |options| {
        connect_with(options, path.clone(), |client_config, handler| {
            let (socket, peer) = tokio::io::duplex(128 * 1024);
            let config = config.clone();
            tokio::spawn(async move {
                let session = server::run_stream(config, socket, Echo::default())
                    .await
                    .unwrap();
                let _ = session.await;
            });
            client::connect_stream(client_config, peer, handler)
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
    options.trusted_fingerprint = Some(fingerprint);
    let Session { folder, terminal } = attempt(options.clone()).unwrap();
    assert!(path.exists());
    options.trusted_fingerprint = None;
    options.password.clear();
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
    let second = attempt(options.clone()).unwrap();
    let records = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{records}@revoked * {host_public}\n")).unwrap();
    assert!(matches!(
        attempt(options.clone()),
        Err(ConnectError::ChangedKey(_))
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

    terminal.resize(97, 33).unwrap();
    terminal.send(b"pwd\r".to_vec()).unwrap();
    let receive = || {
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(5), terminal.recv())
                .await
                .unwrap()
                .unwrap()
        })
    };
    assert_eq!(receive(), b"97x33");
    assert_eq!(receive(), b"pwd\r");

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
    channels: HashMap<ChannelId, Channel<server::Msg>>,
    shell: Option<ChannelId>,
}

impl server::Handler for Echo {
    type Error = russh::Error;
    async fn auth_publickey(&mut self, user: &str, _: &PublicKey) -> Result<Auth, Self::Error> {
        Ok(if user == "user" {
            Auth::Accept
        } else {
            Auth::reject()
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
        session.channel_success(channel)?;
        let files = self.channels.remove(&channel).unwrap().into_stream();
        russh_sftp::server::run(files, Memory::default()).await;
        Ok(())
    }
    async fn pty_request(
        &mut self,
        id: ChannelId,
        _: &str,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        _: &[(Pty, u32)],
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)
    }
    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        self.shell = Some(id);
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
        if self.shell == Some(id) {
            session.data(id, bytes.to_vec())?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct Memory {
    files: HashMap<String, Vec<u8>>,
    listed: bool,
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
    async fn opendir(&mut self, id: u32, handle: String) -> Result<Handle, StatusCode> {
        self.listed = false;
        Ok(Handle { id, handle })
    }
    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, StatusCode> {
        if self.listed {
            return Err(StatusCode::Eof);
        }
        self.listed = true;
        if handle.starts_with("/map") {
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
                    (parent == handle).then(|| File::new(name, attrs))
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
    async fn close(&mut self, id: u32, _: String) -> Result<Status, StatusCode> {
        Ok(ok(id))
    }
    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        if path == "/map" || MAP.contains(&(path.as_str(), None)) {
            return Ok(Attrs {
                id,
                attrs: directory(),
            });
        }
        if !self.files.contains_key(&path) {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(Attrs {
            id,
            attrs: regular(),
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
        assert_eq!(file.len() as u64, offset);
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
