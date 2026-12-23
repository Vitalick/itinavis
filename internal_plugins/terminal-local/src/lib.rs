//! Interactive local sessions using ConPTY on Windows and a Unix PTY elsewhere.

mod telnet;
pub mod transport;

use async_channel::{Receiver, Sender, TrySendError};
use itinavis_terminal::{Emulation, Session, SessionEnd};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    ffi::OsString,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, mpsc},
    thread,
    time::Duration,
};

/// Program and arguments are passed separately, never through an intermediary shell.
#[derive(Clone, Debug)]
pub struct Command {
    program: PathBuf,
    args: Vec<OsString>,
    plugin_settings: Option<String>,
}

impl Command {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            plugin_settings: None,
        }
    }

    pub fn args(mut self, args: impl IntoIterator<Item = impl Into<OsString>>) -> Self {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Settings are scoped to this launch and never change the process environment.
    pub fn plugin_settings(mut self, json: Option<String>) -> Self {
        self.plugin_settings = json;
        self
    }

    fn build(&self, cwd: &Path, emulation: Emulation) -> io::Result<CommandBuilder> {
        // A shell selected while browsing an untrusted folder must not resolve
        // relative to that folder. Reject invalid paths before PTY creation.
        if !self.program.is_absolute() || !cwd.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if !self.program.is_file() || !cwd.is_dir() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut builder = CommandBuilder::new(&self.program);
        builder.cwd(cwd);
        builder.args(&self.args);
        const SETTINGS: &str = "ITINAVIS_PLUGIN_SETTINGS";
        if let Some(json) = &self.plugin_settings {
            builder.env(SETTINGS, json);
        } else {
            builder.env_remove(SETTINGS);
        }
        builder.env("TERM", emulation.term());
        if emulation == Emulation::Xterm256 {
            builder.env("COLORTERM", "truecolor");
        } else {
            builder.env_remove("COLORTERM");
        }
        Ok(builder)
    }
}

#[test]
fn terminal_settings_belong_only_to_the_requested_pty() {
    let exe = std::env::current_exe().unwrap();
    let cwd = exe.parent().unwrap();
    let plain = Command::new(&exe);
    let json = r#"{"example":false}"#;
    let plugin = plain.clone().plugin_settings(Some(json.into()));
    let key = "ITINAVIS_PLUGIN_SETTINGS";
    assert_eq!(
        plugin.build(cwd, Emulation::Xterm256).unwrap().get_env(key),
        Some(std::ffi::OsStr::new(json))
    );
    assert_eq!(
        plain.build(cwd, Emulation::Xterm256).unwrap().get_env(key),
        None
    );
}

/// One local process. Dropping this handle cancels the session independently
/// of any pending write or any consumers of the output stream.
pub struct Terminal {
    input: Sender<Vec<u8>>,
    output: Receiver<Vec<u8>>,
    sizes: mpsc::SyncSender<PtySize>,
    pid: Option<u32>,
    emulation: Emulation,
    status: Arc<OnceLock<SessionEnd>>,
}

impl Terminal {
    /// Call on a worker. Completion of startup is acknowledged only after spawn.
    pub fn open(command: &Command, cwd: &Path, emulation: Emulation) -> io::Result<Self> {
        let builder = command.build(cwd, emulation)?;
        let (input, writes) = async_channel::bounded::<Vec<u8>>(256);
        let (responses, output) = async_channel::bounded(64);
        let (sizes, control) = mpsc::sync_channel(32);
        let (ack, started) = mpsc::sync_channel(1);
        let status = Arc::new(OnceLock::new());
        let result = status.clone();
        // Keep EOF ordered after exit status publication, even on Unix where
        // the reader can observe EIO immediately as the slave closes.
        let finished = responses.clone();
        thread::Builder::new()
            .name("pty-session".into())
            .spawn(move || {
                let launch = || -> io::Result<_> {
                    let pair = native_pty_system()
                        .openpty(PtySize::default())
                        .map_err(io::Error::other)?;
                    let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
                    let mut writer = pair.master.take_writer().map_err(io::Error::other)?;
                    thread::Builder::new()
                        .name("pty-output".into())
                        .spawn(move || {
                            let mut buf = [0; 16 * 1024];
                            loop {
                                match reader.read(&mut buf) {
                                    Ok(0) => break,
                                    Ok(n) => {
                                        // Keep draining even when the owner has gone. Closing a
                                        // Windows pseudoconsole can require a final synchronous write.
                                        if !responses.is_closed() {
                                            let _ = responses.send_blocking(buf[..n].to_vec());
                                        }
                                    }
                                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                                    Err(_) => break,
                                }
                            }
                        })?;
                    let pending = writes.clone();
                    thread::Builder::new()
                        .name("pty-input".into())
                        .spawn(move || {
                            while let Ok(bytes) = pending.recv_blocking() {
                                if pending.is_closed()
                                    || writer
                                        .write_all(&bytes)
                                        .and_then(|_| writer.flush())
                                        .is_err()
                                {
                                    pending.close();
                                    break;
                                }
                            }
                        })?;
                    let child = pair
                        .slave
                        .spawn_command(builder)
                        .map_err(io::Error::other)?;
                    Ok((pair.master, child))
                };
                let (master, mut child) = match launch() {
                    Ok(pair) => pair,
                    Err(error) => {
                        let _ = ack.send(Err(error));
                        return;
                    }
                };
                let _ = ack.send(Ok(child.process_id()));
                let exited = loop {
                    match child.try_wait() {
                        Ok(Some(exit)) => break Ok(exit),
                        Ok(None) => {}
                        Err(_) => break child.wait(),
                    }
                    match control.recv_timeout(Duration::from_millis(40)) {
                        Ok(size) => {
                            let _ = master.resize(control.try_iter().last().unwrap_or(size));
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            #[cfg(unix)]
                            if let Some(pid) = master.process_group_leader().filter(|pid| *pid > 1)
                            {
                                // SAFETY: the foreground group belongs to our still-open PTY.
                                unsafe {
                                    libc::kill(-pid, libc::SIGHUP);
                                }
                            }
                            let _ = child.kill();
                            break child.wait();
                        }
                    }
                };
                let _ = result.set(match exited {
                    Ok(exit) => match exit.signal() {
                        Some(signal) => SessionEnd::Signaled {
                            signal: signal.to_owned(),
                            message: String::new(),
                            // portable-pty supplies a placeholder 1 for a signal.
                            code: None,
                        },
                        None => SessionEnd::Exited(exit.exit_code()),
                    },
                    Err(error) => SessionEnd::Failed(error.to_string()),
                });
                writes.close();
                drop(master);
                drop(finished);
            })?;
        let pid = started.recv().map_err(io::Error::other)??;
        Ok(Self {
            input,
            output,
            sizes,
            pid,
            emulation,
            status,
        })
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.input.close();
        self.output.close();
    }
}

impl Session for Terminal {
    fn output(&self) -> Receiver<Vec<u8>> {
        self.output.clone()
    }

    fn send(&self, bytes: Vec<u8>) -> io::Result<()> {
        self.input.try_send(bytes).map_err(|error| match error {
            TrySendError::Full(_) => io::ErrorKind::WouldBlock.into(),
            TrySendError::Closed(_) => io::ErrorKind::BrokenPipe.into(),
        })
    }

    fn can_send(&self) -> bool {
        !self.input.is_closed() && !self.input.is_full()
    }

    fn repaints_viewport_on_resize(&self) -> bool {
        cfg!(windows)
    }

    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let size = PtySize {
            rows: rows.clamp(1, 32767),
            cols: cols.clamp(1, 32767),
            ..PtySize::default()
        };
        self.sizes.try_send(size).map_err(|err| match err {
            mpsc::TrySendError::Full(_) => io::ErrorKind::WouldBlock.into(),
            mpsc::TrySendError::Disconnected(_) => io::ErrorKind::BrokenPipe.into(),
        })
    }

    fn end_reason(&self) -> Option<&SessionEnd> {
        self.status.get()
    }

    fn emulation(&self) -> Emulation {
        self.emulation
    }
}
