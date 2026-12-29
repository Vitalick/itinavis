//! SSH transport shared by SFTP and an interactive terminal.
// Unit tests run as the host. Native builds call the loader's callbacks.
#[cfg(test)]
use itinavis_plugins as host;
#[cfg(not(test))]
use itinavis_plugins::client as host;

mod channel_policy;
mod exec;
pub use exec::public_key_fingerprint;
pub use itinavis_ssh_api::*;
mod sudo;
#[cfg(test)]
pub use sudo::SudoAccess;
pub use sudo::SudoPassword;
#[cfg(test)]
#[path = "../../sftp-plugin/src/files/mod.rs"]
mod files;
mod forward;
#[cfg(test)]
#[path = "../../../sdk/native/sftp.rs"]
mod sftp;

mod keepalive;
mod key_files;
pub use key_files::write_key_file;
mod login;
mod rotation;
pub use login::{Guide, key_fingerprint};
#[cfg(test)]
mod openssh;
mod terminal;
#[cfg(test)]
mod tests;
mod tree;

use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::Duration,
};

#[cfg(test)]
use files::Session as SftpSession;
use host::{Plugin, require};
#[cfg(test)]
use itinavis_files::Location;
use itinavis_terminal::SessionEnd;
use russh::{
    Channel, ChannelMsg, client,
    keys::{self, HashAlg, PrivateKeyWithHashAlg, PublicKey, known_hosts},
};
pub use terminal::Terminal;
use thiserror::Error;
use tokio::runtime::Builder;
use zeroize::Zeroizing;

pub trait ChannelIo: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin> ChannelIo for T {}
pub type Stream = Box<dyn ChannelIo>;

#[cfg(not(test))]
pub struct FileChannel {
    pub connection: Connection,
    pub stream: Stream,
    pub elevated: bool,
    pub password: bool,
}
#[cfg(test)]
type FileChannel = Location;

#[cfg(test)]
/// SFTP starts in the server's canonical login directory.
pub struct Session {
    pub folder: Location,
    pub terminal: Terminal,
}

/// An authenticated transport. A session can open either kind of channel on demand.
#[derive(Clone)]
pub struct Connection {
    endpoint: (String, u16),
    login: String,
    verified_host: Option<String>,
    disconnect: Arc<keepalive::Monitor>,
    ssh: Arc<client::Handle<HostKey>>,
    runtime: Arc<tokio::runtime::Runtime>,
    via: Option<Arc<Self>>,
}

/// A changed key requires a separate, verified rotation in an interactive login.
#[derive(Debug, Error)]
pub enum ConnectError {
    #[error("Unknown SSH host key ({0})")]
    UnknownKey(String),
    #[error("SSH host key changed ({0})")]
    ChangedKey(String),
    #[error("SSH host key changed ({fingerprint}). Cannot replace it: {reason}")]
    BlockedRotation {
        fingerprint: String,
        reason: RotationBlock,
    },
    #[error("Revoked SSH host key ({0})")]
    RevokedKey(String),
    #[error("SSH authentication rejected")]
    Authentication,
    #[error("SSH login cancelled")]
    Cancelled,
    #[error("No usable identity from the SSH agent")]
    NoIdentity,
    #[error("Could not unlock private key")]
    UnlockKey,
    #[error("Private key unavailable")]
    KeyUnavailable,
    #[error("SSH request rejected: {0}")]
    Rejected(&'static str),
    #[error("Elevated SFTP requires the system OpenSSH sftp-server and sudo authorization")]
    SudoUnavailable,
    #[error("Sudo did not authorize the SFTP service")]
    SudoDenied,
    #[error("invalid or duplicate forwarding rule for port {0}")]
    InvalidForward(u16),
    #[error("could not listen on local port {0}")]
    LocalForward(u16),
    #[error("could not listen on remote port {0}")]
    RemoteForward(u16),
    #[error(transparent)]
    Ssh(#[from] russh::Error),
    #[error(transparent)]
    Keys(#[from] keys::Error),
    #[cfg(test)]
    #[error(transparent)]
    Sftp(#[from] russh_sftp::client::error::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

struct HostKey {
    verified_host: Arc<OnceLock<String>>,
    disconnect: Arc<keepalive::Monitor>,
    host: String,
    port: u16,
    path: PathBuf,
    confirmation: Option<String>,
    events: Option<async_channel::Sender<LoginEvent>>,
    forwarding: Option<forward::Incoming>,
}

impl HostKey {
    fn known(&self, key: &PublicKey) -> Result<bool, ConnectError> {
        // The helper treats all open failures as an empty file. Only a genuinely
        // missing file should let us prompt for trust.
        let records = match std::fs::read_to_string(&self.path) {
            Ok(records) => records,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error.into()),
        };
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        if self
            .confirmation
            .as_ref()
            .is_some_and(|s| s != &fingerprint)
        {
            return Err(ConnectError::ChangedKey(fingerprint));
        }
        // russh's host matcher ignores marker lines. Refuse a revoked key even
        // if it is also present in an ordinary record.
        for line in records.lines() {
            let mut fields = line.split_whitespace();
            if fields.next() == Some("@revoked")
                && let Some(encoded) = fields.nth(2)
                && keys::parse_public_key_base64(encoded)?.key_data() == key.key_data()
            {
                return Err(ConnectError::RevokedKey(fingerprint));
            }
        }
        let known = known_hosts::known_host_keys_path(&self.host, self.port, &self.path)?;
        if known.iter().any(|(_, k)| k.key_data() == key.key_data()) {
            return Ok(true);
        }
        if !known.is_empty() {
            return Err(ConnectError::ChangedKey(fingerprint));
        }
        Ok(false)
    }
}

impl client::Handler for HostKey {
    type Error = ConnectError;

    async fn disconnected(
        &mut self,
        reason: client::DisconnectReason<Self::Error>,
    ) -> Result<(), Self::Error> {
        // russh calls this before dropping the readers for any open channels.
        match reason {
            client::DisconnectReason::ReceivedDisconnect(info) => {
                let message = if info.message.trim().is_empty() {
                    format!("{:?}", info.reason_code)
                } else {
                    info.message
                };
                self.disconnect
                    .record(itinavis_terminal::ConnectionEvent::ServerDisconnect(
                        info.reason_code as u32,
                    ));
                let _ = self
                    .disconnect
                    .end
                    .set(SessionEnd::ServerDisconnected(message));
                Ok(())
            }
            client::DisconnectReason::Error(error) => {
                let reason = terminal::disconnect_reason(&error);
                if self.disconnect.end.get().is_none() {
                    use itinavis_terminal::ConnectionEvent;
                    match &reason {
                        SessionEnd::Network { code, .. } => {
                            self.disconnect.record(ConnectionEvent::NetworkError(*code))
                        }
                        SessionEnd::TimedOut => {
                            if let ConnectError::Io(e) | ConnectError::Ssh(russh::Error::IO(e)) =
                                &error
                                && let Some(code) = e.raw_os_error()
                            {
                                self.disconnect
                                    .record(ConnectionEvent::NetworkError(Some(code)));
                            }
                            self.disconnect.record(ConnectionEvent::Timeout);
                        }
                        _ => {}
                    }
                    let _ = self.disconnect.end.set(reason);
                }
                Err(error)
            }
        }
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: ChannelHandle,
        connected_address: &str,
        connected_port: u32,
        originator_address: &str,
        _: u32,
        reply: client::ChannelOpenHandle,
        _: &mut client::Session,
    ) -> Result<(), Self::Error> {
        // Dropping the reply rejects an unsolicited or unrecognised channel.
        if let Some(forwards) = &mut self.forwarding {
            forwards.open(
                connected_address,
                connected_port,
                originator_address,
                channel,
                reply,
            );
        }
        Ok(())
    }

    async fn check_server_key(&mut self, key: &PublicKey) -> Result<bool, Self::Error> {
        let accepted = self.verify_host(key).await?;
        if accepted {
            let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
            if self.verified_host.get_or_init(|| fingerprint.clone()) != &fingerprint {
                return Err(ConnectError::ChangedKey(fingerprint));
            }
        }
        Ok(accepted)
    }
}

impl HostKey {
    async fn verify_host(&mut self, key: &PublicKey) -> Result<bool, ConnectError> {
        let progress = self.events.take();
        if let Some(tx) = &progress {
            login::stage(tx, Stage::HostKey).await?;
        }
        static LEARN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        match self.known(key) {
            Ok(true) => return Ok(true),
            Err(ConnectError::ChangedKey(fp)) if self.confirmation.is_none() => {
                let Some(tx) = progress else {
                    return Err(ConnectError::ChangedKey(fp));
                };
                return self.replace_verified(key, fp, &tx, &LEARN).await;
            }
            Err(error) => return Err(error),
            Ok(false) => {}
        }
        if self.confirmation.is_none() {
            let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
            let Some(tx) = progress else {
                return Err(ConnectError::UnknownKey(fingerprint));
            };
            let question = Prompt::Host {
                algorithm: key.algorithm().to_string(),
                fingerprint,
            };
            if !matches!(login::ask(&tx, question).await?, Answer::Trust) {
                return Err(ConnectError::Cancelled);
            }
        }
        // A second tab can finish its trust decision during this prompt.
        // Re-evaluate the exact key after the user responds and serialize writes.
        let _guard = LEARN.lock().unwrap_or_else(|e| e.into_inner());
        if !self.known(key)? {
            known_hosts::learn_known_hosts_path(&self.host, self.port, key, &self.path)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
/// Connect on a blocking worker, outside of the GUI and any Tokio runtime.
pub fn connect(options: Options) -> Result<Session, ConnectError> {
    Connection::open(options)?.both()
}

impl Connection {
    /// The transport can close even while a file tab keeps this handle alive.
    pub fn is_closed(&self) -> bool {
        self.ssh.is_closed()
    }

    /// Authenticate and verify the host before requesting any service.
    pub fn open(options: Options) -> Result<Self, ConnectError> {
        Self::open_via(options, None)
    }

    /// Connect through an existing authenticated SSH session. Each destination
    /// still completes its own key verification and user authentication.
    pub fn open_via(options: Options, gateway: Option<&Self>) -> Result<Self, ConnectError> {
        Self::open_guided(options, gateway, None)
    }

    /// Dropping the receiver aborts login, including any outstanding prompts.
    pub fn open_guided(
        options: Options,
        gateway: Option<&Self>,
        guide: Option<Guide>,
    ) -> Result<Self, ConnectError> {
        Self::open_with_transport(options, gateway, guide, Transport::default())
    }

    /// Apply profile network settings to the final host. A jump connection keeps
    /// its own settings. The login fails if an enabled listener cannot start.
    pub fn open_with_transport(
        options: Options,
        gateway: Option<&Self>,
        guide: Option<Guide>,
        transport: Transport<'_>,
    ) -> Result<Self, ConnectError> {
        let trust = match itinavis_config::workspace() {
            Some(root) => root.join("known_hosts"),
            None => std::env::home_dir()
                .ok_or(keys::Error::NoHomeDir)?
                .join(".ssh")
                .join("known_hosts"),
        };
        Self::open_with_trust(options, gateway, guide, transport, trust)
    }

    /// The caller selects the trust store. A plugin has separate process-local
    /// statics and must not silently fall back to another workspace.
    pub fn open_with_trust(
        options: Options,
        gateway: Option<&Self>,
        guide: Option<Guide>,
        transport: Transport<'_>,
        trust: PathBuf,
    ) -> Result<Self, ConnectError> {
        if let Some(gateway) = gateway {
            return gateway.jump_guided(options, trust, guide, transport);
        }
        connect_guided(
            options,
            trust,
            guide,
            transport,
            |config, handler| async move {
                let stream = tokio::time::timeout(transport.timeout(), async {
                    let addr = (handler.host.as_str(), handler.port);
                    let addresses = tokio::net::lookup_host(addr)
                        .await?
                        .filter(|addr| transport.accepts(addr))
                        .collect::<Vec<_>>();
                    if addresses.is_empty() {
                        return Err(io::Error::from(io::ErrorKind::AddrNotAvailable).into());
                    }
                    if let Some(tx) = &handler.events {
                        login::stage(tx, Stage::Network).await?;
                    }
                    Ok::<_, ConnectError>(tokio::net::TcpStream::connect(&addresses[..]).await?)
                })
                .await
                .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
                stream.set_nodelay(config.nodelay)?;
                if let Some(tx) = &handler.events {
                    login::stage(tx, Stage::Handshake).await?;
                }
                client::connect_stream(config, handler.observe(stream), handler).await
            },
        )
    }

    #[cfg(test)]
    fn jump(&self, options: Options, trust: PathBuf) -> Result<Self, ConnectError> {
        self.jump_guided(options, trust, None, Transport::default())
    }

    fn jump_guided(
        &self,
        options: Options,
        trust: PathBuf,
        guide: Option<Guide>,
        transport: Transport<'_>,
    ) -> Result<Self, ConnectError> {
        let target = (options.host.to_ascii_lowercase(), options.port);
        for (depth, hop) in std::iter::successors(Some(self), |c| c.via.as_deref()).enumerate() {
            if depth >= 8 || hop.endpoint == target {
                return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
            }
        }
        let mut connection = connect_guided(
            options,
            trust,
            guide,
            transport,
            |config, handler| async move {
                if let Some(tx) = &handler.events {
                    login::stage(tx, Stage::Gateway).await?;
                }
                let channel = tokio::time::timeout(
                    transport.timeout(),
                    self.ssh.channel_open_direct_tcpip(
                        handler.host.clone(),
                        handler.port.into(),
                        "127.0.0.1",
                        0,
                    ),
                )
                .await
                .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
                if let Some(tx) = &handler.events {
                    login::stage(tx, Stage::Handshake).await?;
                }
                client::connect_stream(config, handler.observe(channel.into_stream()), handler)
                    .await
            },
        )?;
        connection.via = Some(Arc::new(self.clone()));
        Ok(connection)
    }

    fn wait<T>(
        &self,
        setup: impl Future<Output = Result<T, ConnectError>>,
    ) -> Result<T, ConnectError> {
        self.runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(30), setup)
                .await
                .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
        })
    }

    /// Open SFTP even on servers that disallow interactive shells.
    pub fn files(&self) -> Result<FileChannel, ConnectError> {
        self.open_sftp(false)
    }

    /// Explicit one-channel request. Never changes the transport's user,
    /// sends a password or falls back to a normal SFTP channel on failure.
    pub fn sudo_files(&self) -> Result<FileChannel, ConnectError> {
        self.open_sftp(true)
    }

    /// Try passwordless access first. Only an explicit sudo password prompt
    /// can yield a single-use challenge on a separate, authenticated channel.
    #[cfg(test)]
    pub fn request_sudo_files(&self) -> Result<SudoAccess, ConnectError> {
        match self.sudo_files() {
            Ok(location) => Ok(SudoAccess::Ready(location)),
            Err(ConnectError::SudoUnavailable) => self.sudo_prompt().map(SudoAccess::Password),
            Err(error) => Err(error),
        }
    }

    pub fn sudo_prompt(&self) -> Result<SudoPassword, ConnectError> {
        require(Plugin::Sftp)?;
        sudo::sudo_challenge(self)
    }

    fn open_sftp(&self, elevated: bool) -> Result<FileChannel, ConnectError> {
        require(Plugin::Sftp)?;
        self.wait(async {
            let stream = if elevated {
                let channel = self.ssh.channel_open_session().await?;
                tokio::time::timeout(Duration::from_secs(10), sudo::sudo_sftp(channel))
                    .await
                    .map_err(|_| ConnectError::SudoUnavailable)?
                    .map_err(|_| ConnectError::SudoUnavailable)?
            } else {
                self.open_subsystem().await?
            };
            match self.channel_ready(stream, elevated, false).await {
                Err(_) if elevated => Err(ConnectError::SudoUnavailable),
                result => result,
            }
        })
    }

    async fn open_subsystem(&self) -> Result<Stream, ConnectError> {
        let mut channel = self.ssh.channel_open_session().await?;
        channel.request_subsystem(true, "sftp").await?;
        accepted(&mut channel, "SFTP").await?;
        Ok(Box::new(channel.into_stream()))
    }
    pub fn copy_stream(&self) -> Result<Stream, ConnectError> {
        require(Plugin::Sftp)?;
        self.wait(self.open_subsystem())
    }
    pub fn endpoint(&self) -> &(String, u16) {
        &self.endpoint
    }

    /// Calls from another DLL do not inherit our Tokio thread-local context.
    pub fn enter_runtime(&self) -> tokio::runtime::EnterGuard<'_> {
        self.runtime.enter()
    }
    pub fn same_scope(&self, b: &Connection) -> bool {
        let a = self;
        a.endpoint == b.endpoint
            && a.login == b.login
            && a.verified_host.is_some()
            && a.verified_host == b.verified_host
            && match (&a.via, &b.via) {
                (None, None) => true,
                // A name like "localhost" is relative to the gateway. Require
                // the very same authenticated hop, not a matching display name.
                (Some(a), Some(b)) => Arc::ptr_eq(&a.ssh, &b.ssh),
                _ => false,
            }
    }

    #[cfg(not(test))]
    async fn channel_ready(
        &self,
        stream: Stream,
        elevated: bool,
        password: bool,
    ) -> Result<FileChannel, ConnectError> {
        Ok(FileChannel {
            connection: self.clone(),
            stream,
            elevated,
            password,
        })
    }

    // Exercise the same provider directly with injectable test transports.
    #[cfg(test)]
    async fn channel_ready(
        &self,
        stream: Stream,
        elevated: bool,
        password: bool,
    ) -> Result<Location, ConnectError> {
        let sftp = if password {
            tokio::time::timeout(Duration::from_secs(10), SftpSession::new(stream))
                .await
                .map_err(|_| ConnectError::SudoDenied)?
                .map_err(|_| ConnectError::SudoDenied)?
        } else {
            SftpSession::new(stream).await?
        };
        let path = files::login_path(sftp.home().await?)?;
        Ok(self.sftp_location(sftp, path, elevated))
    }

    #[cfg(test)]
    fn sftp_location(&self, sftp: SftpSession, path: PathBuf, elevated: bool) -> Location {
        let source = Arc::new(files::Remote {
            connection: self.clone(),
            home: path.clone(),
            copier: Default::default(),
            elevated,
            sftp,
            runtime: self.runtime.clone(),
        });
        Location { source, path }
    }

    /// Each request has a separate PTY, input queue and output stream.
    pub fn terminal(&self) -> Result<Terminal, ConnectError> {
        self.terminal_with_type(itinavis_terminal::Emulation::default())
    }

    /// Request the profile's TERM without changing existing channels.
    pub fn terminal_with_type(
        &self,
        emulation: itinavis_terminal::Emulation,
    ) -> Result<Terminal, ConnectError> {
        self.terminal_with_size(emulation, 80, 24)
    }

    /// Send the initial character dimensions before starting the shell.
    /// Subsequent viewport changes are sent through `Terminal::resize`.
    pub fn terminal_with_size(
        &self,
        emulation: itinavis_terminal::Emulation,
        cols: u16,
        rows: u16,
    ) -> Result<Terminal, ConnectError> {
        let policy = channel_policy::pty()?;
        let shell = self.wait(async {
            let mut shell = self.ssh.channel_open_session().await?;
            shell
                .request_pty(
                    true,
                    emulation.term(),
                    cols.max(1).into(),
                    rows.max(1).into(),
                    0,
                    0,
                    &[],
                )
                .await?;
            accepted(&mut shell, "PTY").await?;
            shell.request_shell(true).await?;
            accepted(&mut shell, "shell").await?;
            Ok(shell)
        })?;
        Ok(Terminal::new(self.clone(), shell, emulation, policy))
    }

    #[cfg(test)]
    fn both(&self) -> Result<Session, ConnectError> {
        Ok(Session {
            folder: self.files()?,
            terminal: self.terminal()?,
        })
    }
}

#[cfg(test)]
fn connect_with<F>(
    options: Options,
    path: PathBuf,
    dial: impl FnOnce(Arc<client::Config>, HostKey) -> F,
) -> Result<Connection, ConnectError>
where
    F: Future<Output = Result<client::Handle<HostKey>, ConnectError>>,
{
    connect_guided(options, path, None, Transport::default(), dial)
}

fn connect_guided<F>(
    mut options: Options,
    path: PathBuf,
    guide: Option<Guide>,
    transport: Transport<'_>,
    dial: impl FnOnce(Arc<client::Config>, HostKey) -> F,
) -> Result<Connection, ConnectError>
where
    F: Future<Output = Result<client::Handle<HostKey>, ConnectError>>,
{
    let password = Zeroizing::new(std::mem::take(&mut options.password));
    let timeout =
        transport
            .timeout()
            .as_secs()
            .max(if guide.is_some() || options.challenges.is_some() {
                180
            } else {
                30
            });
    let host = options.host.to_ascii_lowercase();
    // Never interpolate arbitrary text or patterns into a known_hosts record.
    if !valid_host(&host) || options.port == 0 || options.user.is_empty() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
    }
    require(Plugin::Ssh)?;
    let endpoint = (host.clone(), options.port);
    let (forwarding, listeners) = forward::prepare(transport.forwards);
    let verified_host = Arc::new(OnceLock::new());
    let disconnect = Arc::new(keepalive::Monitor::new(transport));
    let handler = HostKey {
        verified_host: verified_host.clone(),
        disconnect: disconnect.clone(),
        host,
        port: options.port,
        path,
        confirmation: options.trusted_fingerprint.take(),
        events: guide.as_ref().map(|g| g.events.clone()),
        forwarding,
    };
    let runtime = Arc::new(
        Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?,
    );
    let setup = async {
        let mut config = client::Config {
            nodelay: transport.nodelay.unwrap_or(true),
            ..Default::default()
        };
        // Enabling flate2 in russh also makes pre-auth zlib available. Never
        // offer that algorithm, including when a profile inherits defaults.
        use russh::compression::{NONE, ZLIB_LEGACY};
        config.preferred.compression =
            std::borrow::Cow::Borrowed(if transport.compression == Some(true) {
                &[ZLIB_LEGACY, NONE]
            } else {
                &[NONE]
            });
        let mut ssh = dial(Arc::new(config), handler).await?;
        if let Some(guide) = &guide {
            guide
                .authenticate(&mut ssh, &options.user, &password)
                .await?;
        } else {
            ssh = authenticate(
                ssh,
                &options.user,
                &password,
                options.private_key.as_deref(),
                options.agent,
                options.challenges.as_ref(),
            )
            .await?;
        }
        let ssh = Arc::new(ssh);
        disconnect.authenticated(&ssh);
        if let Some(listeners) = listeners {
            listeners
                .start(&ssh, transport.forwards, guide.as_ref())
                .await?;
        }
        Ok(ssh)
    };
    let ssh = runtime.block_on(async {
        let setup = async {
            if let Some(guide) = &guide {
                tokio::select! {
                    biased;
                    _ = guide.events.closed() => Err(ConnectError::Cancelled),
                    result = setup => result,
                }
            } else {
                setup.await
            }
        };
        tokio::time::timeout(Duration::from_secs(timeout), setup)
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
    })?;
    Ok(Connection {
        via: None,
        endpoint,
        login: std::mem::take(&mut options.user),
        verified_host: verified_host.get().cloned(),
        disconnect,
        ssh,
        runtime,
    })
}

type ChannelHandle = Channel<client::Msg>;

async fn authenticate(
    mut ssh: client::Handle<HostKey>,
    user: &str,
    password: &str,
    private_key: Option<&Path>,
    agent: Option<Agent>,
    challenges: Option<&async_channel::Sender<Challenge>>,
) -> Result<client::Handle<HostKey>, ConnectError> {
    if let Some(tx) = challenges {
        use client::KeyboardInteractiveAuthResponse as Response;
        let mut reply = ssh
            .authenticate_keyboard_interactive_start(user, None)
            .await?;
        for _ in 0..16 {
            match reply {
                Response::Success => return Ok(ssh),
                Response::InfoRequest {
                    instructions,
                    prompts,
                    ..
                } if prompts.len() <= 8 => {
                    let clean = |s: &str| {
                        s.chars()
                            .filter(|c| !c.is_control())
                            .take(512)
                            .collect::<String>()
                    };
                    let (back, receiver) = async_channel::bounded(1);
                    let challenge = Challenge {
                        instructions: clean(&instructions),
                        prompts: prompts.iter().map(|p| clean(&p.prompt)).collect(),
                        reply: back,
                    };
                    tx.send(challenge)
                        .await
                        .map_err(|_| ConnectError::Authentication)?;
                    let mut answers = receiver
                        .recv()
                        .await
                        .map_err(|_| ConnectError::Authentication)?;
                    reply = ssh
                        .authenticate_keyboard_interactive_respond(std::mem::take(&mut *answers))
                        .await?;
                }
                _ => break,
            }
        }
        return Err(ConnectError::Authentication);
    }
    if let Some(agent) = agent {
        return authenticate_agent(ssh, user, agent).await;
    }
    let auth = if let Some(path) = private_key {
        let passphrase = (!password.is_empty()).then_some(password);
        let key = keys::load_secret_key(path, passphrase)?;
        let hash = if matches!(key.algorithm(), keys::Algorithm::Rsa { .. }) {
            ssh.best_supported_rsa_hash().await?.flatten()
        } else {
            None
        };
        ssh.authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
            .await?
    } else if password.is_empty() {
        ssh.authenticate_none(user).await?
    } else {
        ssh.authenticate_password(user, password).await?
    };
    if !auth.success() {
        return Err(ConnectError::Authentication);
    }

    Ok(ssh)
}

mod local_agent;
use keys::agent::AgentIdentity;
use local_agent::LocalAgent;
pub use local_agent::manage::{add_identity, agent_keys};

async fn authenticate_agent(
    mut ssh: client::Handle<HostKey>,
    user: &str,
    choice: Agent,
) -> Result<client::Handle<HostKey>, ConnectError> {
    let mut agent = local_agent::connect(choice).await?;
    // Keep attempts bounded. Never fall back to a password or forward the agent.
    for identity in agent.request_identities().await?.into_iter().take(4) {
        if use_identity(&mut ssh, user, identity, &mut agent)
            .await?
            .success()
        {
            return Ok(ssh);
        }
    }
    Err(ConnectError::Authentication)
}

async fn use_identity(
    ssh: &mut client::Handle<HostKey>,
    user: &str,
    identity: AgentIdentity,
    agent: &mut LocalAgent,
) -> Result<client::AuthResult, ConnectError> {
    let hash = if matches!(
        identity.public_key().algorithm(),
        keys::Algorithm::Rsa { .. }
    ) {
        ssh.best_supported_rsa_hash().await?.flatten()
    } else {
        None
    };
    match identity {
        AgentIdentity::PublicKey { key, .. } => {
            ssh.authenticate_publickey_with(user, key, hash, agent)
                .await
        }
        AgentIdentity::Certificate { certificate, .. } => {
            ssh.authenticate_certificate_with(user, certificate, hash, agent)
                .await
        }
    }
    .map_err(|e| io::Error::other(e).into())
}

async fn accepted(channel: &mut ChannelHandle, name: &'static str) -> Result<(), ConnectError> {
    while let Some(message) = channel.wait().await {
        match message {
            ChannelMsg::Success => return Ok(()),
            ChannelMsg::Failure | ChannelMsg::Eof | ChannelMsg::Close => break,
            _ => {}
        }
    }
    Err(ConnectError::Rejected(name))
}
