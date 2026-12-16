//! Built-in client TLS for network plugins. Only the host links rustls and
//! Ring. Plugins own their sockets and lend them for one operation at a time.

#[path = "../../../sdk/native/tls.rs"]
mod abi;

#[cfg(test)]
mod tests;

use abi::{Api, Failure, Handle, Operation, Request, Socket, guarded};
use rustls::{ClientConfig, ClientConnection, RootCertStore, Stream, pki_types::ServerName};
use std::io::{self, ErrorKind, Read, Write};
use std::sync::Arc;

/// Register once during host startup, before loading network plugins.
pub fn install() {
    // SAFETY: this entry point implements the exact v1 ABI and its table
    // remains valid until process exit.
    unsafe { itinavis_plugins::register_builtin(c"itinavis_tls_v1", itinavis_tls_v1) };
}

/// Returns the immutable v1 service table. The host registry publishes this
/// function rather than relying on platform-specific executable exports.
pub extern "C" fn itinavis_tls_v1() -> *const std::ffi::c_void {
    static API: Api = Api {
        config,
        drop_config,
        session,
        drop_session,
        exchange,
    };
    std::ptr::from_ref(&API).cast()
}

fn client_config(roots: RootCertStore) -> io::Result<Arc<ClientConfig>> {
    if roots.is_empty() {
        return Err(io::Error::new(ErrorKind::NotFound, "no trusted TLS roots"));
    }
    let builder =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?;
    Ok(Arc::new(
        builder.with_root_certificates(roots).with_no_client_auth(),
    ))
}

/// # Safety
/// The caller must pass the error slot from `abi::call`.
unsafe extern "C" fn config(err: *mut Failure) -> Handle {
    // SAFETY: the error slot is exclusively borrowed for this operation.
    unsafe {
        guarded(err, || {
            let mut roots = RootCertStore::empty();
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            Ok(Box::into_raw(Box::new(client_config(roots)?)).cast())
        })
    }
}

/// # Safety
/// Release a live configuration once, after all calls using it have returned.
unsafe extern "C" fn drop_config(handle: Handle) {
    // SAFETY: config allocated this Box. Each session has its own Arc.
    unsafe { drop(Box::from_raw(handle.cast::<Arc<ClientConfig>>())) }
}

struct Session {
    connection: ClientConnection,
    closing: bool,
}

/// # Safety
/// `handle` must be a live configuration, `host` a readable slice of `len`
/// bytes, and `err` the caller's exclusive error slot.
unsafe extern "C" fn session(
    handle: Handle,
    host: *const u8,
    len: usize,
    err: *mut Failure,
) -> Handle {
    // SAFETY: the configuration and host are borrowed for this call only.
    let config = unsafe { &*handle.cast::<Arc<ClientConfig>>() };
    // SAFETY: the caller provided a readable slice for the hostname.
    let bytes = unsafe { std::slice::from_raw_parts(host, len) };
    let create = || {
        let host = std::str::from_utf8(bytes).map_err(|_| ErrorKind::InvalidInput)?;
        let name = ServerName::try_from(host)
            .map_err(|e| io::Error::new(ErrorKind::InvalidInput, e))?
            .to_owned();
        let connection =
            ClientConnection::new(Arc::clone(config), name).map_err(io::Error::other)?;
        Ok(Box::into_raw(Box::new(Session {
            connection,
            closing: false,
        }))
        .cast())
    };
    // SAFETY: the error slot is exclusively borrowed for this operation.
    unsafe { guarded(err, create) }
}

/// # Safety
/// Release the session once, with no outstanding calls.
unsafe extern "C" fn drop_session(handle: Handle) {
    // SAFETY: the caller returns the original unique Box allocated in session.
    unsafe { drop(Box::from_raw(handle.cast::<Session>())) }
}

/// # Safety
/// `handle` is an exclusive live session. The caller must lend its socket,
/// request buffers and the error slot for the full duration of this call.
unsafe extern "C" fn exchange(
    handle: Handle,
    mut socket: Socket,
    request: Request,
    err: *mut Failure,
) -> usize {
    // SAFETY: the session is exclusively borrowed for this operation.
    let session = unsafe { &mut *handle.cast::<Session>() };
    // SAFETY: decode only borrows buffers until drive returns. Both the
    // transport and the error slot remain valid throughout the call.
    unsafe { guarded(err, || session.drive(&mut socket, request.decode()?)) }
}

impl Session {
    fn drive(&mut self, socket: &mut (impl Read + Write), op: Operation<'_>) -> io::Result<usize> {
        // complete_io can report partial progress on a nonblocking socket.
        // Do not announce a connected session until the final flight is sent.
        if self.connection.is_handshaking() {
            socket.flush()?;
            while self.connection.is_handshaking() {
                if self.connection.complete_io(socket)? == (0, 0) {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
            }
        }
        let mut stream = Stream::new(&mut self.connection, socket);
        match op {
            Operation::Handshake | Operation::Flush => stream.flush()?,
            Operation::Read([]) | Operation::Write([]) => return Ok(0),
            Operation::Read(buf) => return stream.read(buf),
            Operation::Write(_) if self.closing => return Err(ErrorKind::BrokenPipe.into()),
            Operation::Write(buf) => {
                // Drain pending records before accepting new plaintext. After
                // acceptance, Stream reports the count even on a blocked send.
                if stream.conn.wants_write() {
                    stream.flush()?;
                }
                return stream.write(buf);
            }
            Operation::Shutdown => {
                if !self.closing {
                    self.closing = true;
                    stream.conn.send_close_notify();
                }
                stream.flush()?;
            }
        }
        Ok(0)
    }
}

impl Socket {
    fn invoke(&mut self, op: Operation<'_>) -> io::Result<usize> {
        // SAFETY: only exchange constructs a Socket, which borrows a valid
        // transport. The callback completes before any further use of it.
        op.call(|req, err| unsafe { (self.exchange)(self.context, req, err) })
    }
}

impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.invoke(Operation::Read(buf))
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.invoke(Operation::Write(buf))? {
            0 if !buf.is_empty() => Err(ErrorKind::WriteZero.into()),
            count => Ok(count),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.invoke(Operation::Flush).map(|_| ())
    }
}
