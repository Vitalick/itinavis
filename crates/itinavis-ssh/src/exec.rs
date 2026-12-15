//! A bounded SSH exec request with independent output streams and no PTY.
use super::channel_policy::{self, Extended};
use super::{ChannelMsg, ConnectError, Connection, HashAlg, keys};
use std::{io, path::Path, time::Duration};

const MAX_OUTPUT: usize = 8 * 1024 * 1024;

pub struct CommandOutput {
    pub status: u32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub fn public_key_fingerprint(path: &Path) -> Result<String, ConnectError> {
    Ok(keys::load_public_key(path)?
        .fingerprint(HashAlg::Sha256)
        .to_string())
}

impl Connection {
    /// Send a single command verbatim to this server. I/O errors and timeouts
    /// leave the remote outcome unknown. Never retry a command automatically.
    pub fn execute(&self, command: &str, timeout: Duration) -> Result<CommandOutput, ConnectError> {
        if command.trim().is_empty() || command.contains('\0') || timeout.is_zero() {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        let extended = channel_policy::exec()?;
        self.runtime.block_on(async {
            let deadline = tokio::time::Instant::now()
                .checked_add(timeout)
                .ok_or(io::ErrorKind::InvalidInput)
                .map_err(io::Error::from)?;
            let mut channel = tokio::time::timeout_at(deadline, self.ssh.channel_open_session())
                .await
                .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
            let result = tokio::time::timeout_at(deadline, async {
                channel.exec(true, command.as_bytes()).await?;
                let mut stdout = Vec::new();
                let mut stderr = Vec::new();
                let mut status = None;
                let mut signal = None;
                let mut accepted = false;
                while let Some(message) = channel.wait().await {
                    match message {
                        ChannelMsg::Success => {
                            accepted = true;
                            channel.eof().await?;
                        }
                        ChannelMsg::Failure => return Err(ConnectError::Rejected("exec")),
                        ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
                        ChannelMsg::ExtendedData { data, .. } => match extended {
                            Extended::Stdout => stdout.extend_from_slice(&data),
                            Extended::Stderr => stderr.extend_from_slice(&data),
                            Extended::Ignore => {}
                        },
                        ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                        ChannelMsg::ExitSignal { signal_name, .. } => {
                            signal = channel_policy::signal_status(&signal_name);
                        }
                        ChannelMsg::Close => break,
                        _ => {}
                    }
                    if stdout.len() + stderr.len() > MAX_OUTPUT {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "SSH command output exceeds 8 MiB",
                        )
                        .into());
                    }
                }
                if !accepted {
                    return Err(ConnectError::Rejected("exec"));
                }
                let status = status.or(signal).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::UnexpectedEof, "server sent no exit status")
                })?;
                Ok(CommandOutput {
                    status,
                    stdout,
                    stderr,
                })
            })
            .await;
            let _ = tokio::time::timeout(Duration::from_secs(1), channel.close()).await;
            result.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
        })
    }
}
