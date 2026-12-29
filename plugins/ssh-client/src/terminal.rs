//! A bounded queue isolates GPUI from the provider's blocking output read.
//! Keyboard input and resize never wait for the output pump.
use super::*;
use async_channel::Receiver;
use itinavis_terminal::{Session, SessionEnd};
use std::sync::OnceLock;
use wire::{CLOSE, READ, RESIZE, SEND, SESSION_END, STATUS, WRITABLE};

struct Channel {
    handle: Arc<Handle>,
    client: Client,
    output: Receiver<Vec<u8>>,
    emulation: Emulation,
    status: Arc<OnceLock<SessionEnd>>,
}

fn session_end(client: Client, handle: &Handle) -> io::Result<Option<SessionEnd>> {
    match client.exchange(Some(handle), &[SESSION_END]) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        // A provider predating SESSION_END still reports numeric exit codes.
        Err(_) => {
            let bytes = client.exchange(Some(handle), &[STATUS])?;
            if bytes.is_empty() {
                return Ok(None);
            }
            let code = bytes.try_into().map_err(|_| io::ErrorKind::InvalidData)?;
            Ok(Some(SessionEnd::Exited(u32::from_le_bytes(code))))
        }
    }
}
impl Channel {
    fn packet(&self, bytes: &[u8]) -> io::Result<Vec<u8>> {
        self.client.exchange(Some(&self.handle), bytes)
    }
}
impl Drop for Channel {
    fn drop(&mut self) {
        self.output.close();
        // Wake a reader blocked in the plugin, then let its last reference go.
        let _ = self.packet(&[CLOSE]);
    }
}
#[derive(Clone)]
pub struct Terminal(Arc<Channel>);
impl Terminal {
    pub(super) fn open(id: u64, emulation: Emulation) -> io::Result<Self> {
        let client = Client::new(Plugin::Ssh)?;
        let handle = Arc::new(client.handle(id)?);
        let (tx, output) = async_channel::bounded(8);
        let reader = handle.clone();
        let status = Arc::new(OnceLock::new());
        let result = status.clone();
        std::thread::Builder::new()
            .name("ssh-pty".into())
            .spawn(move || {
                let reason = loop {
                    match client.exchange(Some(&reader), &[READ]) {
                        Ok(bytes) if bytes.is_empty() => break session_end(client, &reader),
                        Ok(bytes) => {
                            if tx.send_blocking(bytes).is_err() {
                                return;
                            }
                        }
                        Err(error) => break Err(error),
                    }
                };
                // Publish the cause before dropping the last output sender.
                if let Some(reason) =
                    reason.unwrap_or_else(|e| Some(SessionEnd::PluginFailed(e.to_string())))
                {
                    let _ = result.set(reason);
                }
            })?;
        Ok(Self(Arc::new(Channel {
            handle,
            client,
            output,
            emulation,
            status,
        })))
    }
    pub async fn recv(&self) -> Option<Vec<u8>> {
        self.0.output.recv().await.ok()
    }
    pub fn send(&self, bytes: Vec<u8>) -> io::Result<()> {
        let mut data = Zeroizing::new(Vec::with_capacity(bytes.len() + 1));
        data.push(SEND);
        data.extend_from_slice(&bytes);
        self.0.packet(&data).map(|_| ())
    }
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let [a, b] = cols.to_le_bytes();
        let [c, d] = rows.to_le_bytes();
        self.0.packet(&[RESIZE, a, b, c, d]).map(|_| ())
    }
}

impl Session for Terminal {
    fn output(&self) -> Receiver<Vec<u8>> {
        self.0.output.clone()
    }
    fn send(&self, bytes: Vec<u8>) -> io::Result<()> {
        self.send(bytes)
    }
    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.resize(cols, rows)
    }
    fn can_send(&self) -> bool {
        self.0.packet(&[WRITABLE]).is_ok_and(|v| v == [1])
    }
    fn emulation(&self) -> Emulation {
        self.0.emulation
    }
    fn end_reason(&self) -> Option<&SessionEnd> {
        self.0.status.get()
    }
    fn connection_log(&self) -> Option<itinavis_terminal::ConnectionLog> {
        let bytes = self.0.packet(&[wire::CONNECTION_LOG]).ok()?;
        serde_json::from_slice(&bytes).ok()
    }
}
