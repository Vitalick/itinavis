//! Byte-stream terminals without file channels or inherited login credentials.
mod pipe;
pub use pipe::{PIPE_NAME, PIPE_PREFIX, PIPE_TAG};

use crate::telnet::Telnet;
use async_channel::{Receiver, Sender};
use itinavis_terminal::{Emulation, Session, SessionEnd};
use serial2::SerialPort;
pub use serial2::{CharSize, FlowControl, Parity, StopBits};
use std::{
    io,
    path::PathBuf,
    sync::{Arc, OnceLock},
    thread,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{
    TlsConnector,
    rustls::{ClientConfig, RootCertStore, pki_types::ServerName},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Raw,
    Telnet,
    TelnetTls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Cr,
    Lf,
    CrLf,
}

impl LineEnding {
    fn convert(self, data: Vec<u8>) -> Vec<u8> {
        if self == Self::Cr || !data.contains(&b'\r') {
            return data;
        }
        let mut bytes = Vec::with_capacity(data.len());
        let mut it = data.into_iter().peekable();
        while let Some(b) = it.next() {
            if b == b'\r' {
                if it.peek() == Some(&b'\n') {
                    it.next();
                }
                if self == Self::CrLf {
                    bytes.push(b'\r');
                }
                bytes.push(b'\n');
            } else {
                bytes.push(b);
            }
        }
        bytes
    }
}

#[derive(Clone, Debug)]
pub struct Serial {
    pub device: PathBuf,
    pub baud: u32,
    pub bits: CharSize,
    pub parity: Parity,
    pub stop: StopBits,
    pub flow: FlowControl,
}

pub fn ports() -> io::Result<Vec<PathBuf>> {
    SerialPort::available_ports()
}

impl Serial {
    fn open(&self) -> io::Result<SerialPort> {
        if self.baud == 0 || !ports()?.contains(&self.device) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let mut port = SerialPort::open(&self.device, |mut s: serial2::Settings| {
            s.set_raw();
            s.set_baud_rate(self.baud)?;
            s.set_char_size(self.bits);
            s.set_stop_bits(self.stop);
            s.set_parity(self.parity);
            s.set_flow_control(self.flow);
            Ok(s)
        })?;
        port.set_read_timeout(Duration::from_millis(25))?;
        port.set_write_timeout(Duration::from_secs(3))?;
        Ok(port)
    }
}

#[derive(Debug, Clone)]
pub enum Endpoint {
    Tcp {
        protocol: Protocol,
        host: String,
        port: u16,
    },
    Pipe(PathBuf),
    Serial(Serial),
}

#[derive(Debug, Clone)]
pub struct Profile {
    pub endpoint: Endpoint,
    pub emulation: Emulation,
    pub line_ending: LineEnding,
}

enum Input {
    Data(Vec<u8>),
    Resize(u16, u16),
    Break,
}
pub struct Terminal {
    input: Sender<Input>,
    output: Receiver<Vec<u8>>,
    emulation: Emulation,
    status: Arc<OnceLock<SessionEnd>>,
    serial: bool,
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

#[derive(Debug)]
struct ResolutionError(io::Error);

impl std::fmt::Display for ResolutionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for ResolutionError {}

pub fn is_resolution_error(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|e| e.is::<ResolutionError>())
}

#[test]
fn failed_name_resolution_is_distinct_from_a_network_failure() {
    // A NUL cannot be passed to the OS resolver, so this never contacts DNS.
    for protocol in [Protocol::Raw, Protocol::Telnet, Protocol::TelnetTls] {
        let error = Terminal::open(Profile {
            endpoint: Endpoint::Tcp {
                protocol,
                host: "invalid\0name".into(),
                port: 23,
            },
            emulation: Emulation::default(),
            line_ending: LineEnding::CrLf,
        })
        .err()
        .unwrap();
        assert!(is_resolution_error(&error));
    }
    assert!(!is_resolution_error(
        &io::ErrorKind::ConnectionRefused.into()
    ));
}

async fn open_stream(endpoint: &Endpoint) -> io::Result<Box<dyn Stream>> {
    match endpoint {
        Endpoint::Tcp {
            protocol,
            host,
            port,
        } => {
            if host.trim().is_empty() || *port == 0 {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let addresses = tokio::net::lookup_host((host.as_str(), *port))
                .await
                .map_err(|error| io::Error::new(error.kind(), ResolutionError(error)))?
                .collect::<Vec<_>>();
            if addresses.is_empty() {
                let kind = io::ErrorKind::AddrNotAvailable;
                return Err(io::Error::new(kind, ResolutionError(kind.into())));
            }
            let stream = TcpStream::connect(&addresses[..]).await?;
            stream.set_nodelay(true)?;
            if *protocol != Protocol::TelnetTls {
                return Ok(Box::new(stream));
            }
            let mut roots = RootCertStore::empty();
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            if roots.is_empty() {
                return Err(io::Error::other("No trusted TLS roots"));
            }
            let server = ServerName::try_from(host.clone()).map_err(io::Error::other)?;
            let config = ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth();
            let tls = TlsConnector::from(Arc::new(config))
                .connect(server, stream)
                .await?;
            Ok(Box::new(tls))
        }
        Endpoint::Pipe(path) => pipe::connect(path).await,
        Endpoint::Serial(_) => Err(io::ErrorKind::InvalidInput.into()),
    }
}

struct Worker {
    input: Receiver<Input>,
    output: Sender<Vec<u8>>,
    profile: Profile,
}

impl Worker {
    async fn stream(&self, mut stream: Box<dyn Stream>) -> io::Result<()> {
        let mut terminal = matches!(
            self.profile.endpoint,
            Endpoint::Tcp {
                protocol: Protocol::Telnet | Protocol::TelnetTls,
                ..
            }
        )
        .then(|| Telnet::new(self.profile.emulation));
        let mut buf = [0; 8192];
        loop {
            let mut write = Vec::new();
            tokio::select! {
                _=self.output.closed()=>break,
                next=self.input.recv()=>match next {
                    Ok(Input::Data(bytes))=>{
                        let bytes=self.profile.line_ending.convert(bytes);
                        write=match &terminal {Some(t)=>t.send(&bytes),None=>bytes};
                    },
                    Ok(Input::Resize(cols,rows))=>if let Some(t)=&mut terminal {t.resize(cols,rows,&mut write);},
                    Ok(Input::Break)=>{},
                    Err(_)=>break,
                },
                n=stream.read(&mut buf)=>{
                    let data=&buf[..n?];
                    if data.is_empty(){break;}
                    let bytes=match &mut terminal {
                        Some(t)=>t.feed(data,&mut write),
                        None=>data.to_vec(),
                    };
                    if !bytes.is_empty() && self.output.send(bytes).await.is_err(){break;}
                },
            }
            if !write.is_empty() {
                timeout(Duration::from_secs(5), async {
                    stream.write_all(&write).await?;
                    stream.flush().await
                })
                .await??;
            }
        }
        Ok(())
    }

    fn serial(&self, port: SerialPort) -> io::Result<()> {
        let mut buf = [0; 4096];
        while !self.output.is_closed() {
            for _ in 0..32 {
                let Ok(event) = self.input.try_recv() else {
                    break;
                };
                match event {
                    Input::Data(bytes) => {
                        port.write_all(&self.profile.line_ending.convert(bytes))?
                    }
                    Input::Resize(..) => {}
                    Input::Break => {
                        port.set_break(true)?;
                        thread::sleep(Duration::from_millis(250));
                        port.set_break(false)?;
                    }
                }
            }
            match port.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if self.output.send_blocking(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

impl Terminal {
    /// Resolve and connect off the GUI thread. TLS errors never fall back to plaintext.
    pub fn open(profile: Profile) -> io::Result<Self> {
        let (input, rx) = async_channel::bounded(256);
        let (tx, output) = async_channel::bounded(64);
        let status = Arc::new(OnceLock::new());
        let result = status.clone();
        let emulation = profile.emulation;
        let serial = matches!(profile.endpoint, Endpoint::Serial(_));
        let worker = Worker {
            input: rx,
            output: tx,
            profile,
        };
        type Run = Box<dyn FnOnce(&Worker) -> io::Result<()> + Send>;
        let run: Run = if let Endpoint::Serial(settings) = &worker.profile.endpoint {
            let port = settings.open()?;
            Box::new(move |w| w.serial(port))
        } else {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let stream = runtime.block_on(async {
                timeout(
                    Duration::from_secs(12),
                    open_stream(&worker.profile.endpoint),
                )
                .await?
            })?;
            Box::new(move |w| runtime.block_on(w.stream(stream)))
        };
        thread::Builder::new()
            .name("terminal-stream".into())
            .spawn(move || {
                if let Err(e) = run(&worker) {
                    let _ = result.set(if e.kind() == io::ErrorKind::TimedOut {
                        SessionEnd::TimedOut
                    } else {
                        SessionEnd::Failed(e.to_string())
                    });
                }
            })?;
        Ok(Self {
            input,
            output,
            status,
            emulation,
            serial,
        })
    }
    fn enqueue(&self, input: Input) -> io::Result<()> {
        self.input.try_send(input).map_err(|e| {
            if e.is_full() {
                io::ErrorKind::WouldBlock.into()
            } else {
                io::ErrorKind::BrokenPipe.into()
            }
        })
    }
}

impl Session for Terminal {
    fn output(&self) -> Receiver<Vec<u8>> {
        self.output.clone()
    }
    fn send(&self, data: Vec<u8>) -> io::Result<()> {
        self.enqueue(Input::Data(data))
    }
    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.enqueue(Input::Resize(cols, rows))
    }
    fn emulation(&self) -> Emulation {
        self.emulation
    }
    fn end_reason(&self) -> Option<&SessionEnd> {
        self.status.get()
    }
    fn can_send(&self) -> bool {
        !self.input.is_closed() && !self.input.is_full()
    }
    fn send_break(&self) -> io::Result<()> {
        if self.serial {
            self.enqueue(Input::Break)
        } else {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        self.output.close();
        self.input.close();
    }
}
