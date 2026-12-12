use std::{io, sync::Arc};

use async_channel::{Receiver, Sender, TrySendError};
use russh::ChannelMsg;
use tokio::runtime::Runtime;

use super::ChannelHandle;

enum Request {
    Data(Vec<u8>),
    Size(u16, u16),
}

/// One interactive PTY. Clones share both queues, so use one output consumer.
#[derive(Clone)]
pub struct Terminal {
    input: Sender<Request>,
    output: Receiver<Vec<u8>>,
    _runtime: Arc<Runtime>,
}

impl Terminal {
    pub(super) fn new(runtime: Arc<Runtime>, channel: ChannelHandle) -> Self {
        let (input, requests) = async_channel::bounded(256);
        let (responses, output) = async_channel::bounded(64);
        runtime.spawn(async move {
            let (mut reader, writer) = channel.split();
            let read = async {
                while let Some(message) = reader.wait().await {
                    match message {
                        ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                            if responses.send(data.to_vec()).await.is_err() {
                                break;
                            }
                        }
                        ChannelMsg::Close | ChannelMsg::Eof => break,
                        _ => {}
                    }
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
            _runtime: runtime,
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
