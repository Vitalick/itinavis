//! SSH control messages over the native SDK. Terminals use raw bytes for I/O.
use super::*;

/// A changed key requires a separate, verified rotation in an interactive login.
#[derive(Debug, Error, Serialize, Deserialize)]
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
    Rejected(String),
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
    #[error("{0}")]
    Ssh(String),
    #[error("{0}")]
    Keys(String),
    #[error("{0}")]
    Sftp(String),
    #[error(transparent)]
    Io(
        #[from]
        #[serde(with = "io_error")]
        std::io::Error,
    ),
}

mod io_error {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::io::{Error, ErrorKind};
    const KINDS: &[ErrorKind] = &[
        ErrorKind::Other,
        ErrorKind::TimedOut,
        ErrorKind::ConnectionRefused,
        ErrorKind::AddrNotAvailable,
        ErrorKind::NotFound,
        ErrorKind::InvalidInput,
        ErrorKind::InvalidData,
        ErrorKind::PermissionDenied,
        ErrorKind::ConnectionReset,
        ErrorKind::BrokenPipe,
        ErrorKind::WouldBlock,
        ErrorKind::Interrupted,
        ErrorKind::NotConnected,
        ErrorKind::UnexpectedEof,
        ErrorKind::Unsupported,
        ErrorKind::AlreadyExists,
    ];
    pub fn serialize<S: Serializer>(error: &Error, out: S) -> Result<S::Ok, S::Error> {
        (
            KINDS
                .iter()
                .position(|k| *k == error.kind())
                .unwrap_or_default(),
            error.to_string(),
        )
            .serialize(out)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Error, D::Error> {
        let (kind, message) = <(usize, String)>::deserialize(input)?;
        Ok(Error::new(
            KINDS.get(kind).copied().unwrap_or(ErrorKind::Other),
            message,
        ))
    }
}

#[derive(Serialize, Deserialize)]
pub struct Login {
    pub method: AuthMethod,
    pub host: String,
    pub keys: Vec<PathBuf>,
    pub preferred: Option<String>,
    pub managed: Vec<(PathBuf, String, Option<String>)>,
}
#[derive(Serialize, Deserialize)]
pub struct Open {
    pub options: Options,
    pub guide: Option<Login>,
    pub challenges: bool,
    pub trust: PathBuf,
    pub connect_timeout_secs: Option<u32>,
    pub keepalive_secs: Option<u32>,
    pub keepalive_max: Option<u8>,
    pub nodelay: Option<bool>,
    pub compression: Option<bool>,
    pub address_family: Option<u8>,
    pub forwards: Vec<PortForward>,
}
#[derive(Serialize, Deserialize)]
pub enum Event {
    Wait,
    Stage(Stage),
    EncryptedKey([u8; 32]),
    Methods {
        password: bool,
        key: bool,
        interactive: bool,
    },
    Prompt(Prompt),
    Accepted(AuthMethod, Option<String>),
    Unlock(usize, Zeroizing<String>),
    Challenge(String, Vec<String>),
    Connected(u64),
}
#[derive(Serialize, Deserialize)]
pub enum Response {
    Answer(Answer),
    #[serde(skip)] // Sent in a zeroized binary packet, never as escaped JSON.
    Unlock(Option<Zeroizing<String>>),
    Challenge(Zeroizing<Vec<String>>),
}
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct AgentKey {
    pub algorithm: String,
    pub comment: String,
    pub fingerprint: String,
    pub certificate: bool,
}

#[derive(Serialize, Deserialize)]
pub enum Request {
    AgentKeys,
    UnloadIdentity(String),
    PublicKey(PathBuf),
    Open(Box<Open>),
    Next(Option<Response>),
    Waiting,
    Closed,
    Files,
    Sudo,
    SudoPrompt,
    Authorize(Zeroizing<String>),
    Terminal(String, u16, u16),
    Execute(String, Duration),
}

// The first byte distinguishes a binary packet from a JSON control message.
pub const SEND: u8 = 1;
pub const RESIZE: u8 = 2;
pub const READ: u8 = 3;
pub const WRITABLE: u8 = 4;
pub const STATUS: u8 = 5;
pub const CLOSE: u8 = 6;
pub const KEY_FINGERPRINT: u8 = 7;
pub const UNLOCK_KEY: u8 = 8;
pub const UNLOCK_FAILED: u8 = 9;
/// Optional JSON session outcome. Older providers only support STATUS.
pub const SESSION_END: u8 = 10;
pub const ADD_IDENTITY: u8 = 11;
pub const KEY_FILE: u8 = 12;
/// Optional sanitized keepalive and transport history.
pub const CONNECTION_LOG: u8 = 13;

/// No private key data or passwords in JSON. Only the local provider reads
/// the source and writes files, returning a public fingerprint to the host.
#[derive(Serialize, Deserialize)]
pub enum KeyFile {
    Create(KeyType),
    Convert(PathBuf),
    Certificate(PathBuf),
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyType {
    Ed25519,
    EcdsaP256,
    Rsa4096,
}
