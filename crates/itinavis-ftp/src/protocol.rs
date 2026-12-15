use super::{invalid, malformed};
#[path = "../../../sdk/native/ftp.rs"]
mod abi;
use itinavis_plugins::{Plugin, dispatch, dispatch_bytes};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned, pki_types::ServerName};
use std::{
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    sync::Arc,
    time::Duration,
};
use zeroize::Zeroizing;
const TIMEOUT: Duration = Duration::from_secs(30);

fn decimal<T: std::str::FromStr>(field: &str) -> io::Result<T> {
    if !field.bytes().all(|c| c.is_ascii_digit()) {
        return Err(malformed());
    }
    field.parse().map_err(|_| malformed())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Plain,
    Explicit,
    Implicit,
}
pub(super) struct Settings {
    host: String,
    pub port: u16,
    mode: Mode,
    user: String,
    password: Zeroizing<String>,
    account: Zeroizing<String>,
    tls: Option<Arc<ClientConfig>>,
}
pub(super) enum Stream {
    Plain(TcpStream),
    Tls(Box<TlsStream>),
}
pub(super) struct TlsStream(StreamOwned<ClientConnection, TcpStream>);
impl Drop for TlsStream {
    fn drop(&mut self) {
        // Close both FTPS channels cleanly, including after the server's data EOF.
        self.0.conn.send_close_notify();
        let _ = self.0.flush();
    }
}
impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(io) => io.read(buf),
            Self::Tls(io) => io.0.read(buf),
        }
    }
}
impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(io) => io.write(buf),
            Self::Tls(io) => io.0.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(io) => io.flush(),
            Self::Tls(io) => io.0.flush(),
        }
    }
}

fn connect(addr: SocketAddr) -> io::Result<TcpStream> {
    let socket = TcpStream::connect_timeout(&addr, TIMEOUT)?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    socket.set_write_timeout(Some(TIMEOUT))?;
    Ok(socket)
}

impl Settings {
    pub fn new(
        host: String,
        port: u16,
        mode: Mode,
        user: &str,
        password: &str,
        account: &str,
    ) -> io::Result<Arc<Self>> {
        if [user, password, account]
            .iter()
            .any(|s| s.chars().any(char::is_control) || s.len() > 4096)
        {
            return Err(invalid());
        }
        let tls = if mode == Mode::Plain {
            None
        } else {
            let mut roots = RootCertStore::empty();
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            if roots.is_empty() {
                return Err(io::Error::new(ErrorKind::NotFound, "No trusted TLS roots"));
            }
            let builder = ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .map_err(|_| invalid())?;
            Some(Arc::new(
                builder.with_root_certificates(roots).with_no_client_auth(),
            ))
        };
        let user = if user.is_empty() { "anonymous" } else { user };
        let password = if user == "anonymous" && password.is_empty() {
            "anonymous@"
        } else {
            password
        };
        Ok(Arc::new(Self {
            host,
            port,
            mode,
            user: user.into(),
            password: Zeroizing::new(password.into()),
            account: Zeroizing::new(account.into()),
            tls,
        }))
    }
    fn secure(&self, socket: TcpStream) -> io::Result<Stream> {
        let Some(config) = self.tls.clone() else {
            return Ok(Stream::Plain(socket));
        };
        let name = ServerName::try_from(self.host.clone()).map_err(|_| invalid())?;
        let mut connection = ClientConnection::new(config, name).map_err(|_| invalid())?;
        let mut socket = socket;
        connection.complete_io(&mut socket)?;
        Ok(Stream::Tls(Box::new(TlsStream(StreamOwned::new(
            connection, socket,
        )))))
    }
    pub fn login(self: &Arc<Self>) -> io::Result<Control> {
        let mut addresses = (self.host.as_str(), self.port).to_socket_addrs()?;
        let socket = addresses
            .find_map(|a| connect(a).ok())
            .ok_or(ErrorKind::NotConnected)?;
        let peer = socket.peer_addr()?;
        let stream = if self.mode == Mode::Implicit {
            self.secure(socket)?
        } else {
            Stream::Plain(socket)
        };
        let mut control = Control {
            settings: self.clone(),
            peer,
            stream: BufReader::new(stream),
        };
        control.reply()?.expect(&[220])?;
        if self.mode == Mode::Explicit {
            control.command("AUTH", "TLS")?.expect(&[234])?;
            if !control.stream.buffer().is_empty() {
                return Err(malformed());
            }
            let Stream::Plain(socket) = control.stream.into_inner() else {
                return Err(invalid());
            };
            control.stream = BufReader::new(self.secure(socket)?);
        }
        if self.mode != Mode::Plain {
            control.command("PBSZ", "0")?.expect(&[200])?;
            control.command("PROT", "P")?.expect(&[200])?;
        }
        let mut response = control.command("USER", &self.user)?;
        if response.code == 331 {
            response = control.command("PASS", &self.password)?;
        }
        if response.code == 332 && !self.account.is_empty() {
            response = control.command("ACCT", &self.account)?;
        }
        response.expect(&[230])?;
        control.command("TYPE", "I")?.expect(&[200])?;
        Ok(control)
    }
}

struct Reply {
    code: u16,
    line: String,
}
impl Reply {
    fn error_kind(&self) -> io::Result<ErrorKind> {
        Ok(
            match dispatch(Plugin::Ftp, abi::REPLY_CLASS, self.code.into())? {
                abi::UNSUPPORTED => ErrorKind::Unsupported,
                abi::DENIED => ErrorKind::PermissionDenied,
                abi::ABORTED => ErrorKind::ConnectionAborted,
                _ => ErrorKind::InvalidData,
            },
        )
    }

    fn expect(&self, codes: &[u16]) -> io::Result<()> {
        if codes.contains(&self.code) {
            return Ok(());
        }
        let kind = self.error_kind()?;
        Err(io::Error::new(kind, format!("FTP response {}", self.code)))
    }
    fn passive_port(&self) -> io::Result<u16> {
        let op = match self.code {
            229 => abi::EPSV_PORT,
            227 => abi::PASV_PORT,
            _ => return Err(malformed()),
        };
        let port = dispatch_bytes(Plugin::Ftp, op, self.line.as_bytes())?;
        u16::try_from(port)
            .ok()
            .filter(|&p| p != 0)
            .ok_or_else(malformed)
    }
}

pub(super) struct Control {
    settings: Arc<Settings>,
    peer: SocketAddr,
    stream: BufReader<Stream>,
}

impl Control {
    fn line(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        (&mut self.stream)
            .take(8192)
            .read_until(b'\n', &mut bytes)?;
        if !bytes.ends_with(b"\r\n") {
            return Err(malformed());
        }
        Ok(bytes)
    }
    fn reply(&mut self) -> io::Result<Reply> {
        let first = self.line()?;
        if first.len() < 5 || !first[..3].iter().all(u8::is_ascii_digit) {
            return Err(malformed());
        }
        let code = std::str::from_utf8(&first[..3])
            .map_err(|_| malformed())?
            .parse()
            .map_err(|_| malformed())?;
        let mut last = first.clone();
        if first[3] == b'-' {
            for _ in 0..256 {
                last = self.line()?;
                if last.starts_with(&first[..3]) && last.get(3) == Some(&b' ') {
                    break;
                }
            }
            if !last.starts_with(&first[..3]) || last.get(3) != Some(&b' ') {
                return Err(malformed());
            }
        } else if first[3] != b' ' && first[3..] != *b"\r\n" {
            return Err(malformed());
        }
        Ok(Reply {
            code,
            line: String::from_utf8_lossy(&last).into_owned(),
        })
    }
    fn command(&mut self, verb: &str, arg: &str) -> io::Result<Reply> {
        if arg.chars().any(char::is_control) {
            return Err(invalid());
        }
        // Avoid fragmenting a command into several tiny TCP packets or TLS records.
        // The same buffer may contain PASS or ACCT.
        let mut line = Zeroizing::new(Vec::with_capacity(verb.len() + arg.len() + 3));
        line.extend_from_slice(verb.as_bytes());
        if !arg.is_empty() {
            line.push(b' ');
            line.extend_from_slice(arg.as_bytes());
        }
        line.extend_from_slice(b"\r\n");
        let stream = self.stream.get_mut();
        stream.write_all(&line)?;
        stream.flush()?;
        self.reply()
    }
    pub fn size(&mut self, path: &str) -> io::Result<u64> {
        let response = self.command("SIZE", path)?;
        response.expect(&[213])?;
        decimal(
            response
                .line
                .strip_prefix("213 ")
                .and_then(|s| s.strip_suffix("\r\n"))
                .ok_or_else(malformed)?,
        )
    }
    pub fn data(&mut self, verb: &str, path: &str, offset: u64) -> io::Result<Stream> {
        let mut response = self.command("EPSV", "")?;
        if self.peer.is_ipv4() && response.error_kind()? == ErrorKind::Unsupported {
            response = self.command("PASV", "")?;
            response.expect(&[227])?;
        } else {
            response.expect(&[229])?;
        }
        // Never open a connection to an address from a PASV response.
        let mut address = self.peer;
        address.set_port(response.passive_port()?);
        let socket = connect(address)?;
        if offset > 0 {
            self.command("REST", &offset.to_string())?.expect(&[350])?;
        }
        self.command(verb, path)?.expect(&[125, 150])?;
        self.settings.secure(socket)
    }
}

pub(super) struct Transfer {
    control: Control,
    stream: Option<Stream>,
    remaining: Option<u64>,
    confirmed: bool,
}
impl Transfer {
    pub fn new(control: Control, stream: Stream, remaining: Option<u64>) -> Self {
        Self {
            control,
            stream: Some(stream),
            remaining,
            confirmed: false,
        }
    }
}
impl Read for Transfer {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() || self.confirmed {
            return Ok(0);
        }
        let result = self
            .stream
            .as_mut()
            .ok_or(ErrorKind::ConnectionAborted)?
            .read(buffer);
        if let Ok(n) = result
            && n > 0
        {
            if let Some(remaining) = &mut self.remaining {
                let Some(next) = remaining.checked_sub(n as u64) else {
                    self.stream.take();
                    return Err(malformed());
                };
                *remaining = next;
            }
            return Ok(n);
        }
        if matches!(&result, Err(error) if error.kind() == ErrorKind::Interrupted) {
            return result;
        }
        self.stream.take();
        result?;
        self.control.reply()?.expect(&[226, 250])?;
        if self.remaining.is_some_and(|remaining| remaining > 0) {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.confirmed = true;
        Ok(0)
    }
}

#[test]
fn module_decodes_only_well_formed_passive_ports() {
    let reply = |code, text: &str| Reply {
        code,
        line: text.into(),
    };
    assert_eq!(
        reply(229, "229 OK (!!!65535!)").passive_port().unwrap(),
        65535
    );
    assert_eq!(
        reply(227, "227 OK (192,0,2,4,8,1)").passive_port().unwrap(),
        2049
    );
    for (code, text) in [
        (229, "229 OK (|||0|)"),
        (229, "229 OK (|||+21|)"),
        (229, "229 OK (|||65536|)"),
        (229, "229 OK (|||1234|extra)"),
        (227, "227 OK (256,0,2,4,8,1)"),
        (227, "227 OK (192,0,2,4,8,1,1)"),
        (227, "227 OK (192,0,2,4,0,0)"),
    ] {
        assert_eq!(
            reply(code, text).passive_port().unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }
    assert_eq!(reply(522, "").error_kind().unwrap(), ErrorKind::Unsupported);
    assert_eq!(
        reply(530, "").error_kind().unwrap(),
        ErrorKind::PermissionDenied
    );
}
