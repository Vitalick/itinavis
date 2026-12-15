use itinavis_terminal::{Emulation, Session};
use std::{
    io,
    sync::{Arc, OnceLock},
};

use async_channel::{Receiver, Sender, TrySendError};
use russh::ChannelMsg;
use tokio::runtime::Runtime;

use super::{ChannelHandle, channel_policy};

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
    status: Arc<OnceLock<u32>>,
    _runtime: Arc<Runtime>,
    _via: Option<Arc<super::Connection>>,
}

impl Terminal {
    pub(super) fn new(
        runtime: Arc<Runtime>,
        channel: ChannelHandle,
        emulation: Emulation,
        via: Option<Arc<super::Connection>>,
        policy: channel_policy::Pty,
    ) -> Self {
        let (input, requests) = async_channel::bounded(policy.input);
        let (responses, output) = async_channel::bounded(policy.output);
        let status = Arc::new(OnceLock::new());
        let result = status.clone();
        runtime.spawn(async move {
            let (mut reader, writer) = channel.split();
            let read = async {
                let mut signal = None;
                while let Some(message) = reader.wait().await {
                    match message {
                        ChannelMsg::ExtendedData { .. } if !policy.merge_extended => {}
                        ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                            if !data.is_empty() && responses.send(data.to_vec()).await.is_err() {
                                break;
                            }
                        }
                        ChannelMsg::ExitStatus { exit_status } => {
                            let _ = result.set(exit_status);
                        }
                        ChannelMsg::ExitSignal { signal_name, .. } => {
                            signal = channel_policy::signal_status(&signal_name);
                        }
                        // SSH EOF ends the data stream only. OpenSSH can deliver
                        // exit-status between EOF and channel close.
                        ChannelMsg::Close => break,
                        _ => {}
                    }
                }
                if let Some(status) = signal {
                    let _ = result.set(status);
                }
            };
            let write = async {
                while let Ok(request) = requests.recv().await {
                    let sent = match request {
                        Request::Data(bytes) => writer.data_bytes(bytes).await,
                        Request::Size(cols, rows) => {
                            writer.window_change(cols.into(), rows.into(), 0, 0).await
                        }
                    };
                    if sent.is_err() {
                        break;
                    }
                }
            };
            // A blocked paste must not stop the receive window from advancing.
            tokio::select! {
                () = read => {},
                () = write => {},
            }
            responses.close();
            requests.close();
            let _ = writer.close().await;
        });
        Self {
            input,
            output,
            emulation,
            status,
            _runtime: runtime,
            _via: via,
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

    fn exit_code(&self) -> Option<u32> {
        self.status.get().copied()
    }
}
