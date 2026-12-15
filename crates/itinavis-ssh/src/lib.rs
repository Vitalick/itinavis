//! SSH transport shared by SFTP and an interactive terminal.
mod channel_policy;
mod exec;
pub use exec::{CommandOutput, public_key_fingerprint};
mod files;
pub use files::{SudoAccess, SudoPassword};
mod forward;
pub use forward::PortForward;
mod login;
mod rotation;
pub use login::{
    Answer, AuthMethod, Candidate, Guide, LoginEvent, MANAGED_PREFIX, ManagedKey, Prompt, Stage,
    key_fingerprint,
};
pub use rotation::RotationBlock;
#[cfg(test)]
mod openssh;
mod terminal;
#[cfg(test)]
mod tests;

use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::Duration,
};

use itinavis_files::Location;
use itinavis_plugins::{Plugin, require};
use russh::{
    Channel, ChannelMsg, client,
    keys::{self, HashAlg, PrivateKeyWithHashAlg, PublicKey, known_hosts},
};
use russh_sftp::client::SftpSession;
pub use terminal::Terminal;
use thiserror::Error;
use tokio::runtime::Builder;
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Agent {
    OpenSsh,
    Pageant,
}

/// One SSH keyboard-interactive round. Dropping the challenge cancels authentication.
pub struct Challenge {
    pub instructions: String,
    pub prompts: Vec<String>,
    reply: async_channel::Sender<Zeroizing<Vec<String>>>,
}

impl Challenge {
    pub fn answer(&self, answers: Vec<String>) -> bool {
        let answers = Zeroizing::new(answers);
        answers.len() == self.prompts.len() && self.reply.try_send(answers).is_ok()
    }
}

/// One connection attempt. The password doubles as the passphrase for a key.
#[derive(Clone)]
pub struct Options {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub private_key: Option<PathBuf>,
    pub agent: Option<Agent>,
    pub challenges: Option<async_channel::Sender<Challenge>>,
    /// Set only after the user verifies this exact fingerprint for this endpoint.
    pub trusted_fingerprint: Option<String>,
}

impl Drop for Options {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.password);
    }
}

/// Optional profile overrides, borrowed until the login completes.
#[derive(Clone, Copy, Default)]
pub struct Transport<'a> {
    /// Seconds to wait for DNS and the TCP connection, or the jump channel.
    pub connect_timeout_secs: Option<u32>,
    /// Zero disables SSH keepalive requests.
    pub keepalive_secs: Option<u32>,
    /// Number of unanswered keepalives before disconnecting. Zero disables the limit.
    pub keepalive_max: Option<u8>,
    /// Override TCP_NODELAY for a direct connection.
    pub nodelay: Option<bool>,
    /// Prefer delayed compression, negotiated only after authentication.
    pub compression: Option<bool>,
    /// Restrict local name resolution to IPv4 (4) or IPv6 (6).
    pub address_family: Option<u8>,
    pub forwards: &'a [PortForward],
}

impl Transport<'_> {
    fn accepts(self, address: &std::net::SocketAddr) -> bool {
        match self.address_family {
            None | Some(0) => true,
            Some(4) => address.is_ipv4(),
            Some(6) => address.is_ipv6(),
            _ => false,
        }
    }

    fn timeout(self) -> Duration {
        Duration::from_secs(self.connect_timeout_secs.unwrap_or(30).clamp(1, 600).into())
    }

    fn keepalive(self) -> Option<Duration> {
        let secs = self.keepalive_secs.unwrap_or(30).min(3600);
        (secs != 0).then(|| Duration::from_secs(secs.into()))
    }
}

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
    #[error(transparent)]
    Sftp(#[from] russh_sftp::client::error::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

struct HostKey {
    verified_host: Arc<OnceLock<String>>,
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

/// Check whether a server address can be used as a literal host in known_hosts.
pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_:".contains(&c))
}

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
                client::connect_stream(config, stream, handler).await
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
                client::connect_stream(config, channel.into_stream(), handler).await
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
    pub fn files(&self) -> Result<Location, ConnectError> {
        self.open_sftp(false)
    }

    /// Explicit one-channel request. Never changes the transport's user,
    /// sends a password or falls back to a normal SFTP channel on failure.
    pub fn sudo_files(&self) -> Result<Location, ConnectError> {
        self.open_sftp(true)
    }

    /// Try passwordless access first. Only an explicit sudo password prompt
    /// can yield a single-use challenge on a separate, authenticated channel.
    pub fn request_sudo_files(&self) -> Result<SudoAccess, ConnectError> {
        match self.sudo_files() {
            Ok(location) => Ok(SudoAccess::Ready(location)),
            Err(ConnectError::SudoUnavailable) => files::sudo_challenge(self),
            Err(error) => Err(error),
        }
    }

    fn open_sftp(&self, elevated: bool) -> Result<Location, ConnectError> {
        require(Plugin::Sftp)?;
        let (sftp, path) = self.wait(async {
            let mut channel = self.ssh.channel_open_session().await?;
            let sftp = if elevated {
                tokio::time::timeout(Duration::from_secs(10), files::sudo_sftp(channel))
                    .await
                    .map_err(|_| ConnectError::SudoUnavailable)?
                    .map_err(|_| ConnectError::SudoUnavailable)?
            } else {
                channel.request_subsystem(true, "sftp").await?;
                accepted(&mut channel, "SFTP").await?;
                SftpSession::new(channel.into_stream()).await?
            };
            let path = files::login_path(sftp.canonicalize(".").await?)?;
            Ok((sftp, path))
        })?;
        Ok(self.sftp_location(sftp, path, elevated))
    }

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
        Ok(Terminal::new(
            self.runtime.clone(),
            shell,
            emulation,
            self.via.clone(),
            policy,
        ))
    }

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
    let handler = HostKey {
        verified_host: verified_host.clone(),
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
            keepalive_interval: transport.keepalive(),
            nodelay: transport.nodelay.unwrap_or(true),
            ..Default::default()
        };
        if let Some(max) = transport.keepalive_max {
            config.keepalive_max = usize::from(max);
        }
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

use keys::agent::{
    AgentIdentity,
    client::{AgentClient, AgentStream},
};
type LocalAgent = AgentClient<Box<dyn AgentStream + Send + Unpin>>;

async fn local_agent(choice: Agent) -> Result<LocalAgent, ConnectError> {
    Ok(match choice {
        #[cfg(windows)]
        Agent::OpenSsh => AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent")
            .await?
            .dynamic(),
        #[cfg(windows)]
        Agent::Pageant => AgentClient::connect_pageant().await?.dynamic(),
        #[cfg(unix)]
        Agent::OpenSsh => AgentClient::connect_env().await?.dynamic(),
        #[cfg(not(windows))]
        Agent::Pageant => return Err(io::Error::from(io::ErrorKind::Unsupported).into()),
    })
}

async fn authenticate_agent(
    mut ssh: client::Handle<HostKey>,
    user: &str,
    choice: Agent,
) -> Result<client::Handle<HostKey>, ConnectError> {
    let mut agent = local_agent(choice).await?;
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
