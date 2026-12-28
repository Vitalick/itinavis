//! SSH host adapter. Transport, authentication, and all channels live in
//! the installed provider. Dropping the last handle releases its resource.
use itinavis_files::Location;
use itinavis_fs_sdk::{Client, Handle};
use itinavis_plugins::{Plugin, require};
pub use itinavis_ssh_api::*;
use itinavis_terminal::Emulation;
use serde::de::DeserializeOwned;
use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
pub use wire::ConnectError;
use wire::{Event, Login, Open, Request, Response};
use zeroize::Zeroizing;
#[cfg(test)]
mod live;
mod terminal;
pub use terminal::Terminal;

fn call<T: DeserializeOwned>(parent: Option<&Handle>, request: Request) -> Result<T, ConnectError> {
    Client::new(Plugin::Ssh)?.request::<Result<T, ConnectError>>(parent, request)?
}

// A server can close or time out while the password dialog is still open.
// Prompt wait runs on the login worker; it must also observe UI cancellation.
fn answer<T>(
    pending: &Handle,
    rx: async_channel::Receiver<T>,
    cancelled: impl Fn() -> bool,
) -> Result<T, ConnectError> {
    loop {
        for _ in 0..5 {
            if cancelled() {
                return Err(ConnectError::Cancelled);
            }
            match rx.try_recv() {
                Ok(answer) => return Ok(answer),
                Err(async_channel::TryRecvError::Closed) => return Err(ConnectError::Cancelled),
                Err(async_channel::TryRecvError::Empty) => {
                    std::thread::sleep(Duration::from_millis(20))
                }
            }
        }
        call::<()>(Some(pending), Request::Waiting)?;
    }
}

pub use wire::{AgentKey, KeyFile, KeyType};

pub fn write_key_file(
    operation: KeyFile,
    destination: &Path,
    old: &str,
    new: &str,
) -> Result<String, ConnectError> {
    if old.contains('\0') || new.contains('\0') {
        return Err(ConnectError::KeyUnavailable);
    }
    let metadata = serde_json::to_string(&(operation, destination))
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut packet = Zeroizing::new(String::with_capacity(
        metadata.len() + old.len() + new.len() + 2,
    ));
    packet.push_str(&metadata);
    packet.push('\0');
    packet.push_str(old);
    packet.push('\0');
    packet.push_str(new);
    key_packet(None, wire::KEY_FILE, &packet)
}

pub fn agent_keys() -> Result<Vec<AgentKey>, ConnectError> {
    call(None, Request::AgentKeys)
}

pub fn unload_identity(fingerprint: String) -> Result<Vec<AgentKey>, ConnectError> {
    call(None, Request::UnloadIdentity(fingerprint))
}

pub fn add_identity(path: &Path, passphrase: &str) -> Result<Vec<AgentKey>, ConnectError> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() || passphrase.contains('\0') {
        return Err(ConnectError::KeyUnavailable);
    }
    let mut packet = Zeroizing::new(String::with_capacity(passphrase.len() + 2 + 1024 * 1024));
    packet.push_str(passphrase);
    packet.push('\0');
    let len = file.take(1024 * 1024 + 1).read_to_string(&mut packet)?;
    if len > 1024 * 1024 {
        return Err(ConnectError::KeyUnavailable);
    }
    key_packet(None, wire::ADD_IDENTITY, &packet)
}

pub fn public_key_fingerprint(path: &Path) -> Result<String, ConnectError> {
    call(None, Request::PublicKey(path.into()))
}
pub fn key_fingerprint(text: &str) -> Option<String> {
    key_packet(None, wire::KEY_FINGERPRINT, text).ok().flatten()
}

// Multiline keys would leave escaped copies in the JSON codec's scratch
// buffers. Allocate once and clear the whole packet on every exit path.
fn key_packet<T: DeserializeOwned>(
    parent: Option<&Handle>,
    tag: u8,
    text: &str,
) -> Result<T, ConnectError> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(text.len() + 1));
    bytes.push(tag);
    bytes.extend_from_slice(text.as_bytes());
    let reply = Zeroizing::new(Client::new(Plugin::Ssh)?.exchange(parent, &bytes)?);
    serde_json::from_slice::<Result<T, ConnectError>>(&reply)
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?
}

pub struct Guide {
    pub managed: Vec<ManagedKey>,
    pub method: AuthMethod,
    pub host: String,
    pub keys: Vec<PathBuf>,
    pub preferred: Option<String>,
    pub events: async_channel::Sender<LoginEvent>,
}

pub type SudoPassword = Box<dyn FnOnce(&str) -> Result<Location, ConnectError> + Send>;
pub enum SudoAccess {
    Ready(Location),
    Password(SudoPassword),
}

#[derive(Clone)]
pub struct Connection(Arc<Handle>);

fn attach(stream: channel::Stream) -> Result<Location, ConnectError> {
    let client = Client::new(Plugin::Sftp)?;
    // SAFETY: both exports are required by the loader and have the v1
    // signatures. Both providers remain loaded for the life of the host.
    let (channels, bind) = unsafe {
        (
            itinavis_plugins::native_symbol::<channel::Export>(
                Plugin::Ssh,
                b"itinavis_ssh_channels_v1\0",
            ),
            itinavis_plugins::native_symbol::<channel::Bind>(
                Plugin::Sftp,
                b"itinavis_sftp_bind_v1\0",
            ),
        )
    };
    let (Some(channels), Some(bind)) = (channels, bind) else {
        return Err(ConnectError::SudoUnavailable);
    };
    // SAFETY: these callbacks come from the lifetime-pinned SSH provider.
    unsafe { bind(channels()) };
    // Older versions of either plugin can still use the normal SFTP walker.
    // SAFETY: the two versioned exports agree on the tree-only channel ABI.
    unsafe {
        if let (Some(scan), Some(bind_scan)) = (
            itinavis_plugins::native_symbol::<channel::ScanV2>(
                Plugin::Ssh,
                b"itinavis_ssh_scan_v2\0",
            ),
            itinavis_plugins::native_symbol::<channel::BindScanV2>(
                Plugin::Sftp,
                b"itinavis_sftp_bind_scan_v2\0",
            ),
        ) {
            bind_scan(scan);
        }
        if let (Some(tree), Some(bind_tree)) = (
            itinavis_plugins::native_symbol::<channel::Tree>(
                Plugin::Ssh,
                b"itinavis_ssh_tree_v1\0",
            ),
            itinavis_plugins::native_symbol::<channel::BindTree>(
                Plugin::Sftp,
                b"itinavis_sftp_bind_tree_v1\0",
            ),
        ) {
            bind_tree(tree);
        }
        if let (Some(du), Some(bind_du)) = (
            itinavis_plugins::native_symbol::<channel::Du>(Plugin::Ssh, b"itinavis_ssh_du_v1\0"),
            itinavis_plugins::native_symbol::<channel::BindDu>(
                Plugin::Sftp,
                b"itinavis_sftp_bind_du_v1\0",
            ),
        ) {
            bind_du(du);
        }
        if let (Some(search), Some(bind_search)) = (
            itinavis_plugins::native_symbol::<channel::SearchText>(
                Plugin::Ssh,
                b"itinavis_ssh_search_text_v1\0",
            ),
            itinavis_plugins::native_symbol::<channel::BindSearchText>(
                Plugin::Sftp,
                b"itinavis_sftp_bind_search_text_v1\0",
            ),
        ) {
            bind_search(search);
        }
    }
    let id = client.request::<Result<u64, ConnectError>>(None, stream)??;
    Ok(client.handle(id)?.into_location()?)
}

impl Connection {
    pub fn is_closed(&self) -> bool {
        call(Some(&self.0), Request::Closed).unwrap_or(true)
    }

    pub fn open(options: Options) -> Result<Self, ConnectError> {
        Self::open_via(options, None)
    }
    pub fn open_via(options: Options, gateway: Option<&Self>) -> Result<Self, ConnectError> {
        Self::open_guided(options, gateway, None)
    }
    pub fn open_guided(
        options: Options,
        gateway: Option<&Self>,
        guide: Option<Guide>,
    ) -> Result<Self, ConnectError> {
        Self::open_with_transport(options, gateway, guide, Transport::default())
    }
    pub fn open_with_transport(
        mut options: Options,
        gateway: Option<&Self>,
        guide: Option<Guide>,
        t: Transport<'_>,
    ) -> Result<Self, ConnectError> {
        let client = Client::new(Plugin::Ssh)?;
        let trust = match itinavis_config::workspace() {
            Some(root) => root.join("known_hosts"),
            None => std::env::home_dir()
                .ok_or(io::ErrorKind::NotFound)
                .map_err(io::Error::from)?
                .join(".ssh")
                .join("known_hosts"),
        };
        let challenges = options.challenges.take();
        let login = guide.as_ref().map(|g| Login {
            method: g.method.clone(),
            host: g.host.clone(),
            keys: g.keys.clone(),
            preferred: g.preferred.clone(),
            managed: g
                .managed
                .iter()
                .map(|m| (m.id.clone(), m.name.clone(), m.fingerprint.clone()))
                .collect(),
        });
        let open = Open {
            options,
            guide: login,
            trust,
            challenges: challenges.is_some(),
            connect_timeout_secs: t.connect_timeout_secs,
            keepalive_secs: t.keepalive_secs,
            keepalive_max: t.keepalive_max,
            nodelay: t.nodelay,
            compression: t.compression,
            address_family: t.address_family,
            forwards: t.forwards.to_vec(),
        };
        let pending =
            client.create(gateway.map(|g| g.0.as_ref()), Request::Open(Box::new(open)))?;
        let mut reply = None;
        let cancelled = || {
            guide.as_ref().is_some_and(|g| g.events.is_closed())
                || challenges.as_ref().is_some_and(|c| c.is_closed())
        };
        loop {
            if cancelled() {
                return Err(ConnectError::Cancelled);
            }
            let event: Event = match reply.take() {
                Some(Response::Unlock(Some(key))) => {
                    key_packet(Some(&pending), wire::UNLOCK_KEY, &key)?
                }
                Some(Response::Unlock(None)) => {
                    key_packet(Some(&pending), wire::UNLOCK_FAILED, "")?
                }
                other => call(Some(&pending), Request::Next(other))?,
            };
            let send = |e| {
                guide
                    .as_ref()
                    .ok_or(ConnectError::Cancelled)?
                    .events
                    .send_blocking(e)
                    .map_err(|_| ConnectError::Cancelled)
            };
            match event {
                Event::Connected(id) => return Ok(Self(Arc::new(client.handle(id)?))),
                Event::Wait => {}
                Event::Stage(s) => send(LoginEvent::Stage(s))?,
                Event::EncryptedKey(k) => send(LoginEvent::EncryptedKey(k))?,
                Event::Methods {
                    password,
                    key,
                    interactive,
                } => send(LoginEvent::Methods {
                    password,
                    key,
                    interactive,
                })?,
                Event::Accepted(method, fingerprint) => {
                    send(LoginEvent::Accepted(method, fingerprint))?
                }
                Event::Prompt(prompt) => {
                    let (tx, rx) = async_channel::bounded(1);
                    send(LoginEvent::Prompt(prompt, tx))?;
                    reply = Some(Response::Answer(answer(&pending, rx, cancelled)?));
                }
                Event::Challenge(instructions, prompts) => {
                    let (tx, rx) = async_channel::bounded(1);
                    challenges
                        .as_ref()
                        .ok_or(ConnectError::Cancelled)?
                        .send_blocking(Challenge {
                            instructions,
                            prompts,
                            reply: tx,
                        })
                        .map_err(|_| ConnectError::Cancelled)?;
                    reply = Some(Response::Challenge(answer(&pending, rx, cancelled)?));
                }
                Event::Unlock(index, pass) => {
                    let key = guide
                        .as_ref()
                        .and_then(|g| g.managed.get(index))
                        .ok_or(ConnectError::Cancelled)?;
                    reply = Some(Response::Unlock((key.unlock)(&pass)));
                }
            }
        }
    }

    pub fn execute(&self, command: &str, timeout: Duration) -> Result<CommandOutput, ConnectError> {
        call(Some(&self.0), Request::Execute(command.into(), timeout))
    }

    pub fn files(&self) -> Result<Location, ConnectError> {
        require(Plugin::Sftp)?;
        let id = call(Some(&self.0), Request::Files)?;
        attach(id)
    }

    pub fn request_sudo_files(&self) -> Result<SudoAccess, ConnectError> {
        require(Plugin::Sftp)?;
        // The channel is not privileged until the SFTP provider confirms
        // the handshake. A password may be needed even after SSH exec succeeds.
        match call(Some(&self.0), Request::Sudo).and_then(attach) {
            Ok(location) => Ok(SudoAccess::Ready(location)),
            Err(ConnectError::SudoUnavailable) => {
                let id = call(Some(&self.0), Request::SudoPrompt)?;
                let pending = Client::new(Plugin::Ssh)?.handle(id)?;
                Ok(SudoAccess::Password(Box::new(move |pass| {
                    let id = call(
                        Some(&pending),
                        Request::Authorize(Zeroizing::new(pass.to_owned())),
                    )?;
                    attach(id)
                })))
            }
            Err(error) => Err(error),
        }
    }

    pub fn terminal_with_size(
        &self,
        emulation: Emulation,
        cols: u16,
        rows: u16,
    ) -> Result<Terminal, ConnectError> {
        let id = call(
            Some(&self.0),
            Request::Terminal(emulation.term().to_owned(), cols, rows),
        )?;
        Ok(Terminal::open(id, emulation)?)
    }
}
