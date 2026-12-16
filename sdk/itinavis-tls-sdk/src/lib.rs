//! Borrowed socket adapter for the Itinavis TLS service. The host owns the
//! TLS implementation, its native trust store and all connection state.
//! A plugin can lend a blocking socket or a poll adapter returning WouldBlock.
//! No callback, buffer or transport reference is retained between calls.

#[path = "../../native/tls.rs"]
mod abi;

use abi::{Api, Failure, Handle, Operation, Request, Socket};
use std::ffi::c_void;
use std::io::{self, ErrorKind, Read, Write};
use std::ptr::NonNull;
use std::sync::Arc;

/// A shared TLS policy and session cache. Cloning does not reload certificates.
#[derive(Clone)]
pub struct Config(Arc<SharedConfig>);

struct SharedConfig {
    api: &'static Api,
    handle: NonNull<c_void>,
}

// SAFETY: v1 permits moving and concurrently borrowing a configuration.
// The last Arc releases it only after all session creation calls finish.
unsafe impl Send for SharedConfig {}
// SAFETY: all access to the shared configuration is immutable on the host.
unsafe impl Sync for SharedConfig {}

impl Drop for SharedConfig {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner of the handle returned by config.
        unsafe { (self.api.drop_config)(self.handle.as_ptr()) };
    }
}

impl Config {
    /// Load the host service and system trust roots. Fails if either is absent.
    pub fn new() -> io::Result<Self> {
        type Provider = extern "C" fn() -> *const c_void;
        // SAFETY: v1 denotes a permanent provider of the exact Api table.
        let provider =
            unsafe { itinavis_plugins::builtin_service::<Provider>(b"itinavis_tls_v1\0") }
                .ok_or_else(|| {
                    io::Error::new(ErrorKind::NotFound, "Itinavis TLS service unavailable")
                })?;
        // SAFETY: v1 tables are immutable and remain live until process exit.
        let api = unsafe { provider().cast::<Api>().as_ref() }.ok_or(ErrorKind::InvalidData)?;
        // SAFETY: call lends the exclusive error slot for the full operation.
        let handle = abi::call(|err| unsafe { (api.config)(err) })?;
        let handle = NonNull::new(handle).ok_or(ErrorKind::InvalidData)?;
        Ok(Self(Arc::new(SharedConfig { api, handle })))
    }

    /// Validate a DNS name or IP and create a connection. Pass the host only,
    /// without a port. The session can outlive this configuration.
    pub fn session(&self, host: &str) -> io::Result<Session> {
        let api = self.0.api;
        // SAFETY: the string, configuration and error slot remain borrowed
        // until session creation returns. The host retains its own copies.
        let handle = abi::call(|err| unsafe {
            (api.session)(self.0.handle.as_ptr(), host.as_ptr(), host.len(), err)
        })?;
        let handle = NonNull::new(handle).ok_or(ErrorKind::InvalidData)?;
        Ok(Session { api, handle })
    }
}

/// Exclusive TLS connection. Reuse the same underlying socket for all calls.
/// On WouldBlock retry the operation when the transport is ready. Both
/// directions may be used, in particular during the handshake.
pub struct Session {
    api: &'static Api,
    handle: NonNull<c_void>,
}

// SAFETY: v1 allows moving a session between threads. All operations require
// exclusive access and no socket reference is stored in the session.
unsafe impl Send for Session {}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: exactly one Session owns the live host handle.
        unsafe { (self.api.drop_session)(self.handle.as_ptr()) };
    }
}

impl Session {
    /// Authenticate the peer and flush the last handshake records.
    pub fn handshake(&mut self, socket: &mut (impl Read + Write)) -> io::Result<()> {
        self.exchange(socket, Operation::Handshake).map(|_| ())
    }

    /// Read plaintext, returning zero at an authenticated end of stream.
    pub fn read(&mut self, socket: &mut (impl Read + Write), buf: &mut [u8]) -> io::Result<usize> {
        self.exchange(socket, Operation::Read(buf))
    }

    /// Return the number of plaintext bytes accepted, including any queued
    /// for a later flush. Only retry bytes beyond that count.
    pub fn write(&mut self, socket: &mut (impl Read + Write), buf: &[u8]) -> io::Result<usize> {
        self.exchange(socket, Operation::Write(buf))
    }

    /// Send queued records and flush the transport.
    pub fn flush(&mut self, socket: &mut (impl Read + Write)) -> io::Result<()> {
        self.exchange(socket, Operation::Flush).map(|_| ())
    }

    /// Finish writing with a single close_notify. Retryable after WouldBlock.
    /// Call before dropping the session if a graceful close is required.
    pub fn shutdown(&mut self, socket: &mut (impl Read + Write)) -> io::Result<()> {
        self.exchange(socket, Operation::Shutdown).map(|_| ())
    }

    fn exchange<S: Read + Write>(
        &mut self,
        socket: &mut S,
        op: Operation<'_>,
    ) -> io::Result<usize> {
        let transport = Socket {
            context: std::ptr::from_mut(socket).cast(),
            exchange: transport_io::<S>,
        };
        // SAFETY: the socket and request buffers are exclusively lent to this
        // call. v1 invokes the paired callback synchronously and sequentially.
        op.call(|req, err| unsafe {
            (self.api.exchange)(self.handle.as_ptr(), transport, req, err)
        })
    }
}

/// # Safety
/// The context must be a live, exclusively borrowed S. The request buffers
/// and error slot must remain valid until this callback returns.
unsafe extern "C" fn transport_io<S: Read + Write>(
    context: Handle,
    request: Request,
    err: *mut Failure,
) -> usize {
    // SAFETY: exchange supplies the matching context type for this callback.
    let socket = unsafe { &mut *context.cast::<S>() };
    // SAFETY: the callback borrows the buffers only while the host's call is active.
    let operation = unsafe { request.decode() };
    // SAFETY: the host lent its exclusive error slot for this callback.
    unsafe {
        abi::guarded(err, || match operation? {
            Operation::Read(buf) => socket.read(buf),
            Operation::Write(buf) => socket.write(buf),
            Operation::Flush => socket.flush().map(|_| 0),
            _ => Err(ErrorKind::InvalidInput.into()),
        })
    }
}
