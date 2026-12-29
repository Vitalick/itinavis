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
    Network {
        message: String,
        code: Option<i32>,
    },
    PluginFailed(String),
    KeepaliveTimeout {
        missed: u32,
        limit: u8,
    },
    TimedOut,
    Failed(String),
}

/// Only structured, non-identifying data crosses into the diagnostic log.
/// Free-form SessionEnd details are for the interactive UI only.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConnectionLog {
    pub plugin_version: [u32; 3],
    pub interval_secs: u32,
    pub limit: u8,
    pub started_ms: i64,
    pub last_reply_ms: Option<i64>,
    pub missed: u32,
    pub events: Vec<(i64, ConnectionEvent)>,
}

impl ConnectionLog {
    pub const MAX_EVENTS: usize = 48;
    pub const WINDOW_MS: i64 = 10 * 60 * 1000;

    /// Keep a rolling window even when probes are disabled or very infrequent.
    pub fn trim(&mut self, now: i64) {
        let cutoff = now.saturating_sub(Self::WINDOW_MS);
        self.events.retain(|(at, _)| *at >= cutoff);
        if self.started_ms < cutoff {
            self.started_ms = 0;
        }
        self.last_reply_ms = self.last_reply_ms.filter(|at| *at >= cutoff);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ConnectionEvent {
    Probe,
    Missed(u32),
    Resumed,
    ServerDisconnect(u32),
    NetworkError(Option<i32>),
    Timeout,
    Eof,
}

pub fn timestamp_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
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
    fn connection_log(&self) -> Option<ConnectionLog> {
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
            SessionEnd::Failed(message)
            | SessionEnd::PluginFailed(message)
            | SessionEnd::Network { message, .. } => Some(message.clone()),
            SessionEnd::TimedOut | SessionEnd::KeepaliveTimeout { .. } => {
                Some(io::Error::from(io::ErrorKind::TimedOut).to_string())
            }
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
