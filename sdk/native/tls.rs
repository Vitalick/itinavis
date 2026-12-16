//! Wire contract of the built-in `itinavis_tls_v1` service.
//!
//! The host owns the static function table and all handles. Consumers return
//! each handle to its matching destructor exactly once. Configurations can be
//! shared. A session is exclusive to one caller at a time, including callbacks.
//! Borrowed pointers are valid only until the synchronous call returns.

use std::ffi::c_void;
use std::io::{self, ErrorKind};
use std::panic::{AssertUnwindSafe, catch_unwind};

pub type Handle = *mut c_void;

/// All functions write to the caller's error slot on failure. In that case
/// the returned handle or byte count must be ignored.
#[repr(C)]
pub struct Api {
    pub config: unsafe extern "C" fn(*mut Failure) -> Handle,
    pub drop_config: unsafe extern "C" fn(Handle),
    pub session: unsafe extern "C" fn(Handle, *const u8, usize, *mut Failure) -> Handle,
    pub drop_session: unsafe extern "C" fn(Handle),
    pub exchange: unsafe extern "C" fn(Handle, Socket, Request, *mut Failure) -> usize,
}

/// Synchronous, non-reentrant access to the caller's transport. Only read,
/// write and flush can be sent in this direction.
#[repr(C)]
pub struct Socket {
    pub context: Handle,
    pub exchange: unsafe extern "C" fn(Handle, Request, *mut Failure) -> usize,
}

/// Never pass the in-memory representation of a Rust slice over the ABI.
#[repr(C)]
pub struct Request {
    op: u32,
    data: *mut u8,
    len: usize,
}

/// Local view of a request. Only the raw `Request` crosses the boundary.
pub enum Operation<'a> {
    Handshake,
    Read(&'a mut [u8]),
    Write(&'a [u8]),
    Flush,
    Shutdown,
}

impl Operation<'_> {
    pub fn call(self, f: impl FnOnce(Request, *mut Failure) -> usize) -> io::Result<usize> {
        let (op, data, len) = match self {
            Self::Handshake => (0, std::ptr::null_mut(), 0),
            Self::Read(buf) => (1, buf.as_mut_ptr(), buf.len()),
            Self::Write(buf) => (2, buf.as_ptr().cast_mut(), buf.len()),
            Self::Flush => (3, std::ptr::null_mut(), 0),
            Self::Shutdown => (4, std::ptr::null_mut(), 0),
        };
        let n = call(|err| f(Request { op, data, len }, err))?;
        if n > len {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(n)
    }
}

impl Request {
    /// # Safety
    /// The caller must keep the original slice alive and borrowed for the
    /// returned operation's lifetime. Read buffers must be exclusively writable.
    pub unsafe fn decode<'a>(self) -> io::Result<Operation<'a>> {
        match self.op {
            0 => Ok(Operation::Handshake),
            // SAFETY: the caller guarantees the original exclusive borrow.
            1 => Ok(Operation::Read(unsafe {
                std::slice::from_raw_parts_mut(self.data, self.len)
            })),
            // SAFETY: the shared slice stays valid for this operation.
            2 => Ok(Operation::Write(unsafe {
                std::slice::from_raw_parts(self.data, self.len)
            })),
            3 => Ok(Operation::Flush),
            4 => Ok(Operation::Shutdown),
            _ => Err(ErrorKind::InvalidInput.into()),
        }
    }
}

/// Fixed v1 codes. Never use Rust's private ErrorKind discriminants.
const ERRORS: &[ErrorKind] = &[
    ErrorKind::Other,
    ErrorKind::WouldBlock,
    ErrorKind::Interrupted,
    ErrorKind::UnexpectedEof,
    ErrorKind::WriteZero,
    ErrorKind::InvalidInput,
    ErrorKind::InvalidData,
    ErrorKind::TimedOut,
    ErrorKind::ConnectionReset,
    ErrorKind::ConnectionAborted,
    ErrorKind::NotConnected,
    ErrorKind::BrokenPipe,
    ErrorKind::PermissionDenied,
    ErrorKind::NotFound,
    ErrorKind::Unsupported,
];

/// The caller owns the diagnostic buffer. No allocation crosses modules.
#[repr(C)]
pub struct Failure {
    code: u32,
    len: u32,
    text: [u8; 256],
}

pub fn call<T>(f: impl FnOnce(*mut Failure) -> T) -> io::Result<T> {
    let mut failure = Failure {
        code: 0,
        len: 0,
        text: [0; 256],
    };
    let value = f(&mut failure);
    if failure.code == 0 {
        return Ok(value);
    }
    let kind = ERRORS
        .get(failure.code as usize - 1)
        .copied()
        .unwrap_or(ErrorKind::Other);
    match failure.text.get(..failure.len as usize) {
        Some(text) if !text.is_empty() => Err(io::Error::new(
            kind,
            String::from_utf8_lossy(text).into_owned(),
        )),
        _ => Err(kind.into()),
    }
}

/// # Safety
/// `out` must be the exclusive error slot supplied by `call`.
pub unsafe fn guarded<T: Default>(out: *mut Failure, f: impl FnOnce() -> io::Result<T>) -> T {
    // SAFETY: the caller initialized and exclusively lent this slot.
    let failure = unsafe { &mut *out };
    catch_unwind(AssertUnwindSafe(|| {
        f().unwrap_or_else(|error| {
            failure.code = 1 + ERRORS.iter().position(|k| *k == error.kind()).unwrap_or(0) as u32;
            if error.kind() != ErrorKind::WouldBlock
                && (error.get_ref().is_some() || error.raw_os_error().is_some())
            {
                let message = error.to_string();
                let n = message.floor_char_boundary(failure.text.len());
                failure.text[..n].copy_from_slice(&message.as_bytes()[..n]);
                failure.len = n as u32;
            }
            T::default()
        })
    }))
    .unwrap_or_else(|_| {
        failure.code = 1;
        failure.len = 0;
        T::default()
    })
}
