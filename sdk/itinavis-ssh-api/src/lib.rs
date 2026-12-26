//! Transport-independent SSH profile, key prompts and session settings.
pub mod channel;
pub mod wire;
use async_channel::Sender;
use serde::{Deserialize, Serialize};
use std::{net::IpAddr, path::PathBuf, time::Duration};
use thiserror::Error;
use zeroize::Zeroizing;
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Agent {
    OpenSsh,
    Pageant,
}

impl Agent {
    /// Whether this build can connect to this agent, regardless of its running state.
    pub const fn is_supported(self) -> bool {
        match self {
            Self::OpenSsh => cfg!(any(unix, windows)),
            Self::Pageant => cfg!(windows),
        }
    }
}

/// One SSH keyboard-interactive round. Dropping the challenge cancels authentication.
pub struct Challenge {
    pub instructions: String,
    pub prompts: Vec<String>,
    pub reply: async_channel::Sender<Zeroizing<Vec<String>>>,
}

impl Challenge {
    pub fn answer(&self, answers: Vec<String>) -> bool {
        let answers = Zeroizing::new(answers);
        answers.len() == self.prompts.len() && self.reply.try_send(answers).is_ok()
    }
}

/// One connection attempt. The password doubles as the passphrase for a key.
#[derive(Clone, Serialize, Deserialize)]
pub struct Options {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub private_key: Option<PathBuf>,
    pub agent: Option<Agent>,
    #[serde(skip)]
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
    pub fn accepts(self, address: &std::net::SocketAddr) -> bool {
        match self.address_family {
            None | Some(0) => true,
            Some(4) => address.is_ipv4(),
            Some(6) => address.is_ipv6(),
            _ => false,
        }
    }

    pub fn timeout(self) -> Duration {
        Duration::from_secs(self.connect_timeout_secs.unwrap_or(30).clamp(1, 600).into())
    }

    pub fn keepalive(self) -> Option<Duration> {
        let secs = self.keepalive_secs.unwrap_or(30).min(3600);
        (secs != 0).then(|| Duration::from_secs(secs.into()))
    }
}

/// Check whether a server address can be used as a literal host in known_hosts.
pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_:".contains(&c))
}

/// Bind IPv4 loopback on the client (local) or SSH server (remote).
/// Only explicitly enabled rules start listeners. Dynamic rules are local only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PortForward {
    pub enabled: bool,
    pub remote: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dynamic: bool,
    pub listen_port: u16,
    pub host: String,
    pub port: u16,
}

impl PortForward {
    pub fn validate(&self) -> bool {
        self.listen_port != 0
            && if self.dynamic {
                !self.remote && self.port == 0 && self.host.is_empty()
            } else {
                self.port != 0 && valid_destination(&self.host)
            }
    }
}

pub fn valid_destination(host: &str) -> bool {
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    name.len() <= 253
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        })
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthMethod {
    #[default]
    Auto,
    /// Try the local agent and user-selected identities only.
    PublicKey,
    /// Public key, then interactive prompts, then a password.
    PreferInteractive,
    Name,
    Agent(Agent),
    Key(PathBuf),
    Password,
    Interactive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    Resolve,
    Network,
    Gateway,
    Handshake,
    HostKey,
    Name,
    Agent,
    Key,
    Password,
    Interactive,
    SecondFactor,
    Forward(u16),
    Terminal,
    Files,
}

/// A local key protected by the application. The vault password stays
/// separate from both the SSH passphrase and the remote password.
pub type UnlockIdentity = Box<dyn Fn(&str) -> Option<Zeroizing<String>> + Send + Sync>;
pub struct ManagedKey {
    pub id: PathBuf,
    pub name: String,
    pub fingerprint: Option<String>,
    pub unlock: UnlockIdentity,
}

pub const MANAGED_PREFIX: &str = "itinavis-key:";

#[derive(Serialize, Deserialize)]
pub struct Candidate {
    pub name: String,
    pub fingerprint: Option<String>,
    pub method: AuthMethod,
}

#[derive(Serialize, Deserialize)]
pub enum Prompt {
    AddToAgent {
        fingerprint: String,
    },
    AgentAddFailed,
    Host {
        algorithm: String,
        fingerprint: String,
    },
    ReplaceHost {
        previous: String,
        algorithm: String,
        fingerprint: String,
    },
    Choose(Vec<Candidate>),
    UnlockVault(String),
    Passphrase {
        path: PathBuf,
        fingerprint: Option<String>,
    },
    Password {
        key_rejected: bool,
        second_factor: bool,
    },
    Challenge {
        instructions: String,
        prompts: Vec<String>,
    },
}

#[derive(Serialize, Deserialize)]
pub enum Answer {
    AddToAgent,
    Trust,
    /// Separate consent, never fulfilled by the initial-trust response.
    ReplaceHost {
        previous: String,
        fingerprint: String,
    },
    Choose(usize),
    Secret(Zeroizing<String>),
    Responses(Zeroizing<Vec<String>>),
    Skip,
}

pub enum LoginEvent {
    Stage(Stage),
    /// Hash of the encrypted local key file. It is never sent over SSH.
    EncryptedKey([u8; 32]),
    Methods {
        password: bool,
        key: bool,
        interactive: bool,
    },
    Prompt(Prompt, Sender<Answer>),
    Accepted(AuthMethod, Option<String>),
}

/// Reasons a changed host key cannot be safely replaced in known_hosts.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error, Serialize, Deserialize)]
pub enum RotationBlock {
    #[error("the host name is hashed")]
    Hashed,
    #[error("the entry is shared by several names")]
    Aliases,
    #[error("no unique record for this host and key type")]
    Ambiguous,
    #[error("known_hosts is not a regular file")]
    NonRegular,
    #[error("known_hosts changed during verification")]
    FileChanged,
    #[error("the confirmation no longer matches the fingerprints")]
    StaleConfirmation,
    #[error("could not update and verify known_hosts")]
    Storage,
}

#[derive(Serialize, Deserialize)]
pub struct CommandOutput {
    pub status: u32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}
