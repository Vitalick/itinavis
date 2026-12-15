//! A bounded queue isolates GPUI from the provider's blocking output read.
//! Keyboard input and resize never wait for the output pump.
use super::*;
use async_channel::Receiver;
use itinavis_terminal::Session;
use wire::{CLOSE, READ, RESIZE, SEND, STATUS, WRITABLE};

struct Channel {
    handle: Arc<Handle>,
    client: Client,
    output: Receiver<Vec<u8>>,
    emulation: Emulation,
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
        std::thread::Builder::new()
            .name("ssh-pty".into())
            .spawn(move || {
                while let Ok(bytes) = client.exchange(Some(&reader), &[READ]) {
                    if bytes.is_empty() || tx.send_blocking(bytes).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self(Arc::new(Channel {
            handle,
            client,
            output,
            emulation,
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
    fn exit_code(&self) -> Option<u32> {
        Some(u32::from_le_bytes(
            self.0.packet(&[STATUS]).ok()?.try_into().ok()?,
        ))
    }
}
