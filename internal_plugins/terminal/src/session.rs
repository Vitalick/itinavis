use async_channel::Receiver;
use std::io;

/// Published before the output queue closes. A channel can also close without
/// the peer supplying any of these details.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SessionEnd {
    Exited(u32),
    Signaled {
        signal: String,
        message: String,
        code: Option<u32>,
    },
    ServerDisconnected(String),
    ConnectionClosed,
    TimedOut,
    Failed(String),
}

/// A session has a single reader. Callers must never block the UI to send input.
pub trait Session: Send + Sync + 'static {
    fn output(&self) -> Receiver<Vec<u8>>;
    fn send(&self, bytes: Vec<u8>) -> io::Result<()>;
    fn resize(&self, cols: u16, rows: u16) -> io::Result<()>;
    /// The host repaints its own viewport from row zero after a resize.
    fn repaints_viewport_on_resize(&self) -> bool {
        false
    }
    fn can_send(&self) -> bool;
    fn emulation(&self) -> Emulation;
    fn end_reason(&self) -> Option<&SessionEnd> {
        None
    }
    fn exit_code(&self) -> Option<u32> {
        match self.end_reason()? {
            SessionEnd::Exited(code) => Some(*code),
            SessionEnd::Signaled { code, .. } => *code,
            _ => None,
        }
    }
    fn send_break(&self) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn error(&self) -> Option<String> {
        match self.end_reason()? {
            SessionEnd::Failed(message) => Some(message.clone()),
            SessionEnd::TimedOut => Some(io::Error::from(io::ErrorKind::TimedOut).to_string()),
            _ => None,
        }
    }
}

/// The TERM name, keyboard conventions and device report are independent of
/// the shell executable. Screen parsing uses the shared VT-compatible subset.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Emulation {
    #[default]
    #[serde(rename = "xterm-256color")]
    Xterm256,
    Xterm,
    Vt100,
    Vt220,
    Linux,
    Ansi,
}

impl Emulation {
    pub const ALL: [Self; 6] = [
        Self::Xterm256,
        Self::Xterm,
        Self::Vt100,
        Self::Vt220,
        Self::Linux,
        Self::Ansi,
    ];

    pub fn term(self) -> &'static str {
        match self {
            Self::Xterm256 => "xterm-256color",
            Self::Xterm => "xterm",
            Self::Vt100 => "vt100",
            Self::Vt220 => "vt220",
            Self::Linux => "linux",
            Self::Ansi => "ansi",
        }
    }

    pub fn primary_device_attributes(self) -> &'static [u8] {
        match self {
            Self::Vt100 => b"\x1b[?1;2c",
            Self::Vt220 => b"\x1b[?62;1;2;6;7;8;9c",
            Self::Linux => b"\x1b[?6c",
            Self::Xterm256 | Self::Xterm => b"\x1b[?1;2c",
            Self::Ansi => b"",
        }
    }
}
