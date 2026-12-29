//! SSH disconnect reports are independent of terminal recording. Never
//! serialize SessionEnd itself: even an OS error may contain a private path.
use super::*;
use itinavis_terminal::{ConnectionEvent, ConnectionLog, SessionEnd, timestamp_ms};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    sync::atomic::{AtomicU64, Ordering},
};

mod dialog;
pub(crate) use dialog::recent_disconnects;
#[cfg(all(test, windows))]
pub(crate) use dialog::sample_report;
#[cfg(test)]
mod tests;

const MAX_LOGS: usize = 64;
const MAX_BYTES: u64 = 512 * 1024;
const MAX_FILE: u64 = 16 * 1024;
const MAX_RETRIES: usize = 12;
const RETENTION_MS: u64 = 24 * 60 * 60 * 1000;

pub(crate) fn start_cleanup(cx: &App) {
    let Ok(dir) = directory() else { return };
    let executor = cx.background_executor().clone();
    cx.background_spawn(async move {
        loop {
            let _ = retained(&dir, timestamp_ms() as u64);
            executor.timer(std::time::Duration::from_secs(600)).await;
        }
    })
    .detach();
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum Outcome {
    Exited(u32),
    Signal(Option<u32>),
    Server,
    Channel,
    Closed,
    Network(Option<i32>),
    Limit(u32, u8),
    Timeout,
    Plugin,
    Error,
}

impl Outcome {
    fn from_session(reason: Option<&SessionEnd>) -> Self {
        match reason {
            Some(SessionEnd::Exited(code)) => Self::Exited(*code),
            Some(SessionEnd::Signaled { code, .. }) => Self::Signal(*code),
            Some(SessionEnd::ServerDisconnected(_)) => Self::Server,
            Some(SessionEnd::ConnectionClosed) => Self::Closed,
            Some(SessionEnd::Network { code, .. }) => Self::Network(*code),
            Some(SessionEnd::KeepaliveTimeout { missed, limit }) => Self::Limit(*missed, *limit),
            Some(SessionEnd::TimedOut) => Self::Timeout,
            Some(SessionEnd::PluginFailed(_)) => Self::Plugin,
            Some(SessionEnd::Failed(_)) => Self::Error,
            None => Self::Channel,
        }
    }

    fn description(self) -> String {
        match self {
            Self::Exited(code) => format!("{} {code}", label("terminal.exit_code")),
            Self::Signal(code) => with_code("terminal.end.signal", code),
            Self::Server => label("terminal.end.ssh_server"),
            Self::Channel => label("terminal.end.ssh_channel"),
            Self::Closed => label("terminal.end.ssh_connection"),
            Self::Network(code) => with_code("terminal.end.network", code),
            Self::Limit(missed, limit) => session_end::limit_message(missed, limit),
            Self::Timeout => label("terminal.end.timeout"),
            Self::Plugin => label("terminal.end.plugin"),
            Self::Error => label("terminal.end.ssh_error"),
        }
    }
}

fn with_code(key: &str, code: Option<impl std::fmt::Display>) -> String {
    code.map_or_else(|| label(key), |code| format!("{} ({code})", label(key)))
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum Platform {
    Windows,
    Linux,
    MacOS,
    Other,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Incident {
    number: u64,
    app_version: [u32; 3],
    os: Platform,
    trace: ConnectionLog,
    ended_ms: i64,
    outcome: Outcome,
    attempts: Vec<(i64, Retry)>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) enum Retry {
    Connected,
    Failed,
    Cancelled,
}

fn directory() -> io::Result<PathBuf> {
    settings::config_file("ssh-disconnects")
}

fn file_name(number: u64) -> String {
    format!("ssh-{number:020}.json")
}

fn files(dir: &Path) -> io::Result<Vec<(u64, u64)>> {
    let mut files = Vec::new();
    if !dir.try_exists()? {
        return Ok(files);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(number) = name.to_str().and_then(|s| {
            s.strip_prefix("ssh-")?
                .strip_suffix(".json")?
                .parse::<u64>()
                .ok()
        }) else {
            continue;
        };
        if name == file_name(number).as_str() && entry.file_type()?.is_file() {
            files.push((number, entry.metadata()?.len()));
        }
    }
    files.sort_unstable_by_key(|(id, _)| std::cmp::Reverse(*id));
    Ok(files)
}

// A file's sequence number is its disconnect time in milliseconds. Retrying
// a connection must never extend its lifetime. Exported reports are separate.
fn retained(dir: &Path, now: u64) -> io::Result<Vec<u64>> {
    let mut ids = Vec::new();
    let mut size = 0u64;
    for (number, bytes) in files(dir)? {
        size = size.saturating_add(bytes);
        if now.saturating_sub(number) >= RETENTION_MS || ids.len() >= MAX_LOGS || size > MAX_BYTES {
            match fs::remove_file(dir.join(file_name(number))) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        } else {
            ids.push(number);
        }
    }
    Ok(ids)
}

fn recent(dir: &Path) -> io::Result<Vec<Incident>> {
    let mut logs = Vec::new();
    for number in retained(dir, timestamp_ms() as u64)? {
        let path = dir.join(file_name(number));
        if let Ok(text) = itinavis_config::read_text_limited(&path, MAX_FILE)
            && let Ok(log) = serde_json::from_str::<Incident>(&text)
            && log.number == number
            && log.trace.events.len() <= ConnectionLog::MAX_EVENTS
            && log.attempts.len() <= MAX_RETRIES
        {
            logs.push(log);
        }
    }
    Ok(logs)
}

fn time(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_default()
}

fn version([major, minor, patch]: [u32; 3]) -> String {
    format!("{major}.{minor}.{patch}")
}

impl Incident {
    fn new(trace: ConnectionLog, reason: Option<&SessionEnd>) -> Self {
        Self::at(trace, reason, timestamp_ms())
    }

    fn at(mut trace: ConnectionLog, reason: Option<&SessionEnd>, ended_ms: i64) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        trace.trim(ended_ms);
        let first = ended_ms as u64;
        let number = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                Some(first.max(n + 1))
            })
            .unwrap();
        let number = first.max(number + 1);
        Self {
            number,
            app_version: [
                env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap(),
                env!("CARGO_PKG_VERSION_MINOR").parse().unwrap(),
                env!("CARGO_PKG_VERSION_PATCH").parse().unwrap(),
            ],
            os: match std::env::consts::OS {
                "windows" => Platform::Windows,
                "linux" => Platform::Linux,
                "macos" => Platform::MacOS,
                _ => Platform::Other,
            },
            trace,
            ended_ms,
            outcome: Outcome::from_session(reason),
            attempts: Vec::new(),
        }
    }

    fn unexpected(&self) -> bool {
        !matches!(self.outcome, Outcome::Exited(_))
    }

    fn save(&self, dir: &Path) -> io::Result<()> {
        let now = timestamp_ms() as u64;
        if now.saturating_sub(self.number) >= RETENTION_MS {
            return Ok(());
        }
        let data = serde_json::to_vec(self)?;
        if data.len() as u64 > MAX_FILE {
            return Err(io::ErrorKind::InvalidData.into());
        }
        itinavis_config::write_config(&dir.join(file_name(self.number)), &data)?;
        retained(dir, now)?;
        Ok(())
    }

    fn heading(&self) -> String {
        format!(
            "{}  #{}  ·  {}",
            time(self.ended_ms),
            self.number,
            self.outcome.description()
        )
    }

    fn transport_events(&self) -> Vec<(i64, String)> {
        let mut lines = Vec::new();
        if self.trace.started_ms != 0 {
            lines.push((self.trace.started_ms, label("terminal.ssh_log.started")));
        }
        if let Some(last) = self.trace.last_reply_ms {
            lines.push((last, label("terminal.ssh_log.reply")));
        }
        for &(at, event) in &self.trace.events {
            let description = match event {
                ConnectionEvent::Probe => label("terminal.ssh_log.probe"),
                ConnectionEvent::Missed(n) => format!("{} {n}", label("terminal.ssh_log.missed")),
                ConnectionEvent::Resumed => label("terminal.ssh_log.resumed"),
                ConnectionEvent::ServerDisconnect(code) => {
                    with_code("terminal.end.ssh_server", Some(code))
                }
                ConnectionEvent::NetworkError(code) => with_code("terminal.end.network", code),
                ConnectionEvent::Timeout => label("terminal.end.timeout"),
                ConnectionEvent::Eof => label("terminal.ssh_log.eof"),
            };
            lines.push((at, description));
        }
        lines.sort_by_key(|line| line.0);
        lines
    }

    fn events(&self) -> Vec<(i64, String)> {
        let mut lines = self.transport_events();
        lines.push((self.ended_ms, format!("▶ {}", self.outcome.description())));
        for &(at, retry) in &self.attempts {
            lines.push((
                at,
                label(match retry {
                    Retry::Connected => "terminal.ssh_log.connected",
                    Retry::Failed => "terminal.ssh_log.failed",
                    Retry::Cancelled => "terminal.ssh_log.cancelled",
                }),
            ));
        }
        lines
    }
}

fn report(logs: &[Incident]) -> String {
    let mut text = String::new();
    let mut timeline = Vec::new();
    for log in logs {
        let os = match log.os {
            Platform::Windows => "Windows",
            Platform::Linux => "Linux",
            Platform::MacOS => "macOS",
            Platform::Other => "Other",
        };
        text.push_str(&format!(
            "#{}  Itinavis {} · SSH {} · {os} · Keepalive {} s · {} {}\n",
            log.number,
            version(log.app_version),
            version(log.trace.plugin_version),
            log.trace.interval_secs,
            label("terminal.ssh_log.max"),
            log.trace.limit
        ));
        for (at, event) in log.events() {
            timeline.push((at, log.number, event));
        }
    }
    timeline.sort_by_key(|line| line.0);
    for (at, number, event) in timeline {
        text.push_str(&format!("\n{}  #{number}  {event}", time(at)));
    }
    text
}

#[derive(Default)]
pub(super) struct LogView {
    incident: Option<Incident>,
    expanded: bool,
    failed: bool,
    latest: Option<ConnectionLog>,
    watch: Option<Task<()>>,
}

impl LogView {
    pub(super) fn last_event(&self) -> Option<String> {
        let log = self.incident.as_ref()?;
        let (at, description) = log.transport_events().pop()?;
        Some(format!("{} {description}", time(at)))
    }
}

impl Shell {
    pub(crate) fn before_ssh_reconnect(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if !self.closed || self.locked() {
            return None;
        }
        self.record_ssh_retry(Retry::Connected, cx);
        let snapshot = itinavis_terminal::history::History::capture(self.parser.screen_mut());
        Some(snapshot.searchable_text().trim_end_matches('\n').to_owned())
    }

    pub(crate) fn restore_ssh_output(&mut self, text: &str) {
        // Only rendered text goes into the new scrollback. No escape sequences,
        // keystrokes, automatic replies or terminal modes cross the login.
        for line in text.lines() {
            let line: String = line.chars().filter(|c| !c.is_control()).collect();
            self.parser.process(line.as_bytes());
            self.parser.process(b"\r\n");
        }
        self.display.invalidate();
    }

    pub(super) fn monitor_ssh(terminal: &impl Session, cx: &mut Context<Self>) -> LogView {
        let mut state = LogView {
            latest: terminal.connection_log(),
            ..Default::default()
        };
        if state.latest.is_some() {
            state.watch = Some(cx.spawn(async move |shell, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    if shell
                        .update(cx, |s, cx| {
                            if let Some(log) = s.terminal.connection_log() {
                                let missed = log.missed;
                                if s.ssh_log
                                    .latest
                                    .replace(log)
                                    .is_none_or(|old| old.missed != missed)
                                {
                                    cx.notify();
                                }
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        state
    }

    pub(super) fn finish_ssh_log(&mut self) {
        self.ssh_log.watch = None;
        // A failed plugin may no longer be able to answer the final query.
        let trace = self
            .terminal
            .connection_log()
            .or(self.ssh_log.latest.take());
        if trace.is_none()
            && !matches!(
                self.terminal.end_reason(),
                Some(SessionEnd::PluginFailed(_))
            )
        {
            return;
        }
        let log = Incident::new(trace.unwrap_or_default(), self.terminal.end_reason());
        self.ssh_log.failed =
            log.unexpected() && directory().and_then(|dir| log.save(&dir)).is_err();
        self.ssh_log.incident = Some(log);
    }

    pub(crate) fn record_ssh_retry(&mut self, result: Retry, cx: &mut Context<Self>) {
        if let Some(log) = &mut self.ssh_log.incident
            && log.unexpected()
        {
            if log.attempts.len() == MAX_RETRIES {
                log.attempts.remove(0);
            }
            log.attempts.push((timestamp_ms(), result));
            self.ssh_log.failed = directory().and_then(|dir| log.save(&dir)).is_err();
            cx.notify();
        }
    }
}
