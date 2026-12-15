//! Single-use password challenge on a channel independent of every terminal.
use super::FileChannel;
use crate::{ChannelHandle, ChannelMsg, ConnectError, Connection, accepted};

use std::{
    io::{self, Cursor},
    pin::{Pin, pin},
    task::{Context, Poll, ready},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt, ReadBuf, join},
    time::timeout,
};
use zeroize::Zeroizing;

// Only known system executables are eligible. No path, command, credential
// or other data from a server profile is interpolated into the request.
const SUDO_MARKER: &[u8] = b"ITINAVIS-SFTP";

fn sudo_command(token: Option<&str>) -> String {
    let options = match token {
        Some(token) => format!("-k -S -p {token}"),
        None => "-n".to_owned(),
    };
    format!(
        r#"/bin/sh -c '
for server in /usr/lib/openssh/sftp-server /usr/libexec/openssh/sftp-server /usr/lib/ssh/sftp-server /usr/libexec/sftp-server; do
    if [ -x "$server" ]; then
        printf ITINAVIS-SFTP
        exec /usr/bin/sudo {options} -u root -- "$server"
    fi
done
exit 127'"#
    )
}

pub(super) async fn sudo_sftp(
    mut channel: super::ChannelHandle,
) -> Result<super::Stream, super::ConnectError> {
    channel.exec(true, sudo_command(None).as_bytes()).await?;
    super::accepted(&mut channel, "sudo SFTP").await?;
    let mut stream = channel.into_stream();
    // A forced internal-sftp command can silently ignore exec. In that case
    // the server must not get an elevated badge for an ordinary session.
    let mut prefix = [0; SUDO_MARKER.len()];
    stream.read_exact(&mut prefix).await?;
    if prefix != SUDO_MARKER {
        return Err(super::ConnectError::SudoUnavailable);
    }
    Ok(Box::new(stream))
}

/// A single answer for the specific channel that issued the prompt. Drop to cancel.
pub type SudoPassword = Box<dyn FnOnce(&str) -> Result<FileChannel, ConnectError> + Send>;

#[cfg(test)]
pub enum SudoAccess {
    Ready(FileChannel),
    Password(SudoPassword),
}

// Dropping a raw russh channel does not send SSH_MSG_CHANNEL_CLOSE. In
// particular, dismissing a dialog must not leave a remote sudo waiting on stdin.
struct Pending {
    runtime: tokio::runtime::Handle,
    channel: Option<ChannelHandle>,
    marker: String,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            self.runtime.spawn(async move {
                let _ = channel.close().await;
            });
        }
    }
}

impl Pending {
    fn answer(self, connection: &Connection, password: &str) -> Result<FileChannel, ConnectError> {
        if !valid_password(password) {
            return Err(ConnectError::SudoDenied);
        }
        connection.wait(async {
            let mut writer = self
                .channel
                .as_ref()
                .ok_or(ConnectError::Cancelled)?
                .make_writer();
            {
                let mut line = Zeroizing::new(Vec::with_capacity(password.len() + 1));
                line.extend_from_slice(password.as_bytes());
                line.push(b'\n');
                writer.write_all(&line).await?;
            }
            // Never answer a second prompt. If sudo refuses the command or
            // asks again, no SFTP handshake completes and this channel closes.
            let reader = Handshake::Waiting(Box::new(self), Vec::new());
            connection
                .channel_ready(Box::new(join(reader, writer)), true, true)
                .await
        })
    }
}

// russh's normal stream filters out stderr. Until the first SFTP packet,
// detect a second password prompt so an incorrect answer fails immediately.
// Afterwards the unmodified SSH stream handles the entire transfer.
enum Handshake {
    Waiting(Box<Pending>, Vec<u8>),
    Started(Pin<Box<dyn AsyncRead + Send>>),
}

impl AsyncRead for Handshake {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        loop {
            let (pending, message) = match &mut *self {
                Self::Started(stream) => return stream.as_mut().poll_read(cx, buf),
                Self::Waiting(pending, message) => (pending, message),
            };
            let Some(channel) = &mut pending.channel else {
                return Poll::Ready(Ok(()));
            };
            let event = ready!(pin!(channel.wait()).poll(cx));
            match event {
                Some(ChannelMsg::Data { data }) if !data.is_empty() => {
                    let channel = pending.channel.take().ok_or(io::ErrorKind::UnexpectedEof)?;
                    *self = Self::Started(Box::pin(Cursor::new(data).chain(channel.into_stream())));
                }
                Some(ChannelMsg::ExtendedData { data, ext: 1 }) => {
                    message.extend_from_slice(&data);
                    if message.len() > 8192 || message.ends_with(pending.marker.as_bytes()) {
                        return Poll::Ready(Err(io::ErrorKind::PermissionDenied.into()));
                    }
                }
                None
                | Some(
                    ChannelMsg::Eof
                    | ChannelMsg::Close
                    | ChannelMsg::Failure
                    | ChannelMsg::ExitStatus { .. }
                    | ChannelMsg::ExitSignal { .. },
                ) => return Poll::Ready(Ok(())),
                _ => {}
            }
        }
    }
}

fn valid_password(password: &str) -> bool {
    !password.is_empty() && !password.contains(['\r', '\n', '\0'])
}

pub(crate) fn sudo_challenge(connection: &Connection) -> Result<SudoPassword, ConnectError> {
    let channel = connection.wait(async { Ok(connection.ssh.channel_open_session().await?) })?;
    let mut pending = Pending {
        channel: Some(channel),
        runtime: connection.runtime.handle().clone(),
        marker: format!("ITINAVIS-PASSWORD-{:032x}", rand::random::<u128>()),
    };
    let channel = pending.channel.as_mut().ok_or(ConnectError::Cancelled)?;
    connection.wait(async {
        timeout(
            Duration::from_secs(10),
            wait_for_prompt(channel, &pending.marker),
        )
        .await
        .map_err(|_| ConnectError::SudoUnavailable)?
    })?;
    let connection = connection.clone();
    Ok(Box::new(move |password| {
        pending.answer(&connection, password)
    }))
}

async fn wait_for_prompt(channel: &mut ChannelHandle, marker: &str) -> Result<(), ConnectError> {
    // -k with a command ignores cached authorizations without refreshing them.
    // Only the random hex token enters the fixed command. No user-controlled
    // value, including the password, is present in argv, the environment or a PTY.
    let command = sudo_command(Some(marker));
    channel.exec(true, command.as_bytes()).await?;
    accepted(channel, "sudo SFTP").await?;
    let mut prompt = Prompt::default();
    while let Some(message) = channel.wait().await {
        match message {
            ChannelMsg::Data { data } => prompt.stdout(&data)?,
            ChannelMsg::ExtendedData { data, ext: 1 } => {
                if prompt.stderr(&data, marker.as_bytes())? {
                    return Ok(());
                }
            }
            ChannelMsg::Eof
            | ChannelMsg::Close
            | ChannelMsg::Failure
            | ChannelMsg::ExitStatus { .. }
            | ChannelMsg::ExitSignal { .. } => break,
            _ => {}
        }
    }
    Err(ConnectError::SudoUnavailable)
}

#[derive(Default)]
struct Prompt {
    confirmed: usize,
    messages: Vec<u8>,
}

impl Prompt {
    fn stdout(&mut self, data: &[u8]) -> Result<(), ConnectError> {
        if !SUDO_MARKER[self.confirmed..].starts_with(data) {
            return Err(ConnectError::SudoUnavailable);
        }
        self.confirmed += data.len();
        Ok(())
    }

    fn stderr(&mut self, data: &[u8], marker: &[u8]) -> Result<bool, ConnectError> {
        // sudo may precede the prompt with a lecture. Never render remote
        // text as instructions in a local password dialog.
        if self.confirmed != SUDO_MARKER.len() || self.messages.len() + data.len() > 8192 {
            return Err(ConnectError::SudoUnavailable);
        }
        self.messages.extend_from_slice(data);
        Ok(self.messages.ends_with(marker))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sudo_prompt_must_follow_verified_exec_and_match_the_channel_token() {
        let mut prompt = Prompt::default();
        assert!(prompt.stderr(b"token", b"token").is_err());
        assert!(prompt.stdout(b"other command").is_err());
        prompt.stdout(b"ITINAVIS-").unwrap();
        prompt.stdout(b"SFTP").unwrap();
        assert!(!prompt.stderr(b"lecture\n", b"token").unwrap());
        assert!(!prompt.stderr(b"to", b"token").unwrap());
        assert!(prompt.stderr(b"ken", b"token").unwrap());
        assert!(prompt.stderr(&[0; 8192], b"token").is_err());
    }

    #[test]
    fn sudo_accepts_only_one_line_preserving_spaces() {
        assert!(valid_password(" password with spaces "));
        for invalid in ["", "one\ntwo", "one\rtwo", "one\0two"] {
            assert!(!valid_password(invalid));
        }
    }
}
