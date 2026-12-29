use itinavis_terminal::{Emulation, Session, SessionEnd};
use std::{
    io,
    sync::{Arc, OnceLock},
};

use async_channel::{Receiver, Sender, TrySendError};
use russh::ChannelMsg;

use super::{ChannelHandle, ConnectError, channel_policy};

pub(super) fn disconnect_reason(error: &ConnectError) -> SessionEnd {
    use russh::Error;
    match error {
        ConnectError::Ssh(
            Error::KeepaliveTimeout | Error::ConnectionTimeout | Error::InactivityTimeout,
        ) => SessionEnd::TimedOut,
        ConnectError::Ssh(Error::HUP | Error::Disconnect) => SessionEnd::ConnectionClosed,
        ConnectError::Io(e) | ConnectError::Ssh(Error::IO(e)) => match e.kind() {
            io::ErrorKind::TimedOut => SessionEnd::TimedOut,
            io::ErrorKind::UnexpectedEof => SessionEnd::ConnectionClosed,
            _ => SessionEnd::Network {
                message: e.to_string(),
                code: e.raw_os_error(),
            },
        },
        _ => SessionEnd::Failed(error.to_string()),
    }
}

enum Request {
    Data(Vec<u8>),
    Size(u16, u16),
}

/// One interactive PTY. Clones share both queues, so use one output consumer.
#[derive(Clone)]
pub struct Terminal {
    input: Sender<Request>,
    output: Receiver<Vec<u8>>,
    emulation: Emulation,
    status: Arc<OnceLock<SessionEnd>>,
    connection: super::Connection,
    final_log: Arc<OnceLock<itinavis_terminal::ConnectionLog>>,
}

impl Terminal {
    pub(super) fn new(
        connection: super::Connection,
        channel: ChannelHandle,
        emulation: Emulation,
        policy: channel_policy::Pty,
    ) -> Self {
        let (input, requests) = async_channel::bounded(policy.input);
        let (responses, output) = async_channel::bounded(policy.output);
        let status = Arc::new(OnceLock::new());
        let result = status.clone();
        let disconnect = connection.disconnect.clone();
        let final_log = Arc::new(OnceLock::new());
        let frozen = final_log.clone();
        connection.runtime.spawn(async move {
            let (mut reader, writer) = channel.split();
            let read = async {
                let mut reason = None;
                while let Some(message) = reader.wait().await {
                    match message {
                        ChannelMsg::ExtendedData { .. } if !policy.merge_extended => {}
                        ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                            if !data.is_empty() && responses.send(data.to_vec()).await.is_err() {
                                break;
                            }
                        }
                        ChannelMsg::ExitStatus { exit_status } => {
                            reason = Some(SessionEnd::Exited(exit_status));
                        }
                        ChannelMsg::ExitSignal {
                            signal_name,
                            error_message,
                            ..
                        } => {
                            reason = Some(SessionEnd::Signaled {
                                signal: channel_policy::signal_name(&signal_name).to_owned(),
                                message: error_message,
                                code: channel_policy::signal_status(&signal_name),
                            });
                        }
                        // SSH EOF ends the data stream only. OpenSSH can deliver
                        // exit-status between EOF and channel close.
                        ChannelMsg::Close => return reason,
                        _ => {}
                    }
                }
                // A transport failure drops the reader without CHANNEL_CLOSE.
                // Never overwrite an exit reported by this particular shell.
                reason
                    .or_else(|| disconnect.end.get().cloned())
                    .or(Some(SessionEnd::ConnectionClosed))
            };
            let write = async {
                while let Ok(request) = requests.recv().await {
                    let sent = match request {
                        Request::Data(bytes) => writer.data_bytes(bytes).await,
                        Request::Size(cols, rows) => {
                            writer.window_change(cols.into(), rows.into(), 0, 0).await
                        }
                    };
                    sent?;
                }
                Ok::<_, russh::Error>(())
            };
            // A blocked paste must not stop the receive window from advancing.
            tokio::pin!(read);
            let reason = tokio::select! {
                reason = &mut read => reason,
                result = write => match result {
                    // The writer can observe a dead connection before the
                    // reader drains the final output and disconnect reason.
                    Err(russh::Error::SendError) => read.await,
                    Err(error) => Some(SessionEnd::Failed(error.to_string())),
                    Ok(()) => None,
                },
            };
            if let Some(reason) = reason {
                let _ = result.set(reason);
            }
            let _ = frozen.set(disconnect.snapshot());
            responses.close();
            requests.close();
            let _ = writer.close().await;
        });
        Self {
            input,
            output,
            emulation,
            status,
            connection,
            final_log,
        }
    }

    fn enqueue(&self, request: Request) -> io::Result<()> {
        self.input.try_send(request).map_err(|error| match error {
            TrySendError::Full(_) => io::ErrorKind::WouldBlock.into(),
            TrySendError::Closed(_) => io::ErrorKind::BrokenPipe.into(),
        })
    }

    /// Queue the exact key or paste bytes without blocking the GUI thread.
    pub fn send(&self, bytes: Vec<u8>) -> io::Result<()> {
        self.enqueue(Request::Data(bytes))
    }

    /// Notify the shell of a size change measured in character cells.
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.enqueue(Request::Size(cols.max(1), rows.max(1)))
    }

    /// Receive a chunk of raw terminal output, or None after disconnect.
    pub async fn recv(&self) -> Option<Vec<u8>> {
        self.output.recv().await.ok()
    }
}

impl Session for Terminal {
    fn output(&self) -> Receiver<Vec<u8>> {
        self.output.clone()
    }

    fn send(&self, bytes: Vec<u8>) -> io::Result<()> {
        self.send(bytes)
    }

    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.resize(cols, rows)
    }

    fn can_send(&self) -> bool {
        !self.input.is_closed() && !self.input.is_full()
    }

    fn emulation(&self) -> Emulation {
        self.emulation
    }

    fn end_reason(&self) -> Option<&SessionEnd> {
        self.status.get()
    }

    fn connection_log(&self) -> Option<itinavis_terminal::ConnectionLog> {
        Some(
            self.final_log
                .get()
                .cloned()
                .unwrap_or_else(|| self.connection.disconnect.snapshot()),
        )
    }
}
