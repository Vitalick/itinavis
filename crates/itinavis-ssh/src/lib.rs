//! SSH transport shared by SFTP and an interactive terminal.
mod exec;
pub use exec::{CommandOutput, public_key_fingerprint};
mod files;
mod login;
pub use login::{
    Answer, AuthMethod, Candidate, Guide, LoginEvent, MANAGED_PREFIX, ManagedKey, Prompt, Stage,
    key_fingerprint,
};
#[cfg(test)]
mod openssh;
mod terminal;
#[cfg(test)]
mod tests;

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use itinavis_files::Location;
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

/// SFTP starts in the server's canonical login directory.
pub struct Session {
    pub folder: Location,
    pub terminal: Terminal,
}

/// An authenticated transport. A session can open either kind of channel on demand.
#[derive(Clone)]
pub struct Connection {
    endpoint: (String, u16),
    ssh: Arc<client::Handle<HostKey>>,
    runtime: Arc<tokio::runtime::Runtime>,
    via: Option<Arc<Self>>,
}

/// Unknown keys can be confirmed. A changed key always aborts the connection.
#[derive(Debug, Error)]
pub enum ConnectError {
    #[error("Unknown SSH host key ({0})")]
    UnknownKey(String),
    #[error("SSH host key changed ({0})")]
    ChangedKey(String),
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
    host: String,
    port: u16,
    path: PathBuf,
    confirmation: Option<String>,
    events: Option<async_channel::Sender<LoginEvent>>,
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

    async fn check_server_key(&mut self, key: &PublicKey) -> Result<bool, Self::Error> {
        let progress = self.events.take();
        if let Some(tx) = &progress {
            login::stage(tx, Stage::HostKey).await?;
        }
        if self.known(key)? {
            return Ok(true);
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
        static LEARN: std::sync::Mutex<()> = std::sync::Mutex::new(());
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
        let trust = match itinavis_config::workspace() {
            Some(root) => root.join("known_hosts"),
            None => std::env::home_dir()
                .ok_or(keys::Error::NoHomeDir)?
                .join(".ssh")
                .join("known_hosts"),
        };
        if let Some(gateway) = gateway {
            return gateway.jump_guided(options, trust, guide);
        }
        connect_guided(options, trust, guide, |config, handler| async move {
            let addr = (handler.host.as_str(), handler.port);
            let addresses = tokio::net::lookup_host(addr).await?.collect::<Vec<_>>();
            if let Some(tx) = &handler.events {
                login::stage(tx, Stage::Network).await?;
            }
            let stream = tokio::time::timeout(
                Duration::from_secs(30),
                tokio::net::TcpStream::connect(&addresses[..]),
            )
            .await
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
            stream.set_nodelay(config.nodelay)?;
            if let Some(tx) = &handler.events {
                login::stage(tx, Stage::Handshake).await?;
            }
            client::connect_stream(config, stream, handler).await
        })
    }

    #[cfg(test)]
    fn jump(&self, options: Options, trust: PathBuf) -> Result<Self, ConnectError> {
        self.jump_guided(options, trust, None)
    }

    fn jump_guided(
        &self,
        options: Options,
        trust: PathBuf,
        guide: Option<Guide>,
    ) -> Result<Self, ConnectError> {
        let target = (options.host.to_ascii_lowercase(), options.port);
        for (depth, hop) in std::iter::successors(Some(self), |c| c.via.as_deref()).enumerate() {
            if depth >= 8 || hop.endpoint == target {
                return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
            }
        }
        let mut connection = connect_guided(options, trust, guide, |config, handler| async move {
            if let Some(tx) = &handler.events {
                login::stage(tx, Stage::Gateway).await?;
            }
            let channel = self
                .ssh
                .channel_open_direct_tcpip(
                    handler.host.clone(),
                    handler.port.into(),
                    "127.0.0.1",
                    0,
                )
                .await?;
            if let Some(tx) = &handler.events {
                login::stage(tx, Stage::Handshake).await?;
            }
            client::connect_stream(config, channel.into_stream(), handler).await
        })?;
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
        let (sftp, path) = self.wait(async {
            let mut channel = self.ssh.channel_open_session().await?;
            channel.request_subsystem(true, "sftp").await?;
            accepted(&mut channel, "SFTP").await?;
            let sftp = SftpSession::new(channel.into_stream()).await?;
            let path = files::login_path(sftp.canonicalize(".").await?)?;
            Ok((sftp, path))
        })?;
        let source = Arc::new(files::Remote {
            _via: self.via.clone(),
            endpoint: self.endpoint.clone(),
            sftp,
            runtime: self.runtime.clone(),
        });
        Ok(Location { source, path })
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
    connect_guided(options, path, None, dial)
}

fn connect_guided<F>(
    mut options: Options,
    path: PathBuf,
    guide: Option<Guide>,
    dial: impl FnOnce(Arc<client::Config>, HostKey) -> F,
) -> Result<Connection, ConnectError>
where
    F: Future<Output = Result<client::Handle<HostKey>, ConnectError>>,
{
    let password = Zeroizing::new(std::mem::take(&mut options.password));
    let timeout = if guide.is_some() || options.challenges.is_some() {
        180
    } else {
        30
    };
    let host = options.host.to_ascii_lowercase();
    // Never interpolate arbitrary text or patterns into a known_hosts record.
    if !valid_host(&host) || options.port == 0 || options.user.is_empty() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
    }
    let endpoint = (host.clone(), options.port);
    let handler = HostKey {
        host,
        port: options.port,
        path,
        confirmation: options.trusted_fingerprint.take(),
        events: guide.as_ref().map(|g| g.events.clone()),
    };
    let runtime = Arc::new(
        Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?,
    );
    let setup = async {
        let config = client::Config {
            keepalive_interval: Some(Duration::from_secs(30)),
            nodelay: true,
            ..Default::default()
        };
        let mut ssh = dial(Arc::new(config), handler).await?;
        if let Some(guide) = &guide {
            guide
                .authenticate(&mut ssh, &options.user, &password)
                .await?;
            return Ok(ssh);
        }
        authenticate(
            ssh,
            &options.user,
            &password,
            options.private_key.as_deref(),
            options.agent,
            options.challenges.as_ref(),
        )
        .await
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
        ssh: Arc::new(ssh),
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
