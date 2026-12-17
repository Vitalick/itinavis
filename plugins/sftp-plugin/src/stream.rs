//! Poll SSH without a second network login, blocking I/O threads, or
//! transferring Tokio objects between dynamically linked Rust runtimes.
use itinavis_fs_sdk::{get, release, store};
use itinavis_ssh_api::channel::*;
use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Waker},
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

extern "C" fn notify(token: u64, done: bool) {
    if done {
        release(token)
    } else if let Ok(waker) = get::<Waker>(token) {
        waker.wake_by_ref()
    }
}

struct Lease {
    api: &'static Channels,
    id: u64,
}
struct TreeOutput<'a> {
    remaining: usize,
    emit: &'a mut dyn FnMut(&[u8]) -> io::Result<()>,
    check: &'a dyn Fn() -> io::Result<()>,
    error: Option<io::Error>,
}

unsafe extern "C" fn receive_tree(
    context: *mut std::ffi::c_void,
    data: *const u8,
    len: usize,
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: tree lends this output exclusively for each synchronous call.
        let out = unsafe { &mut *context.cast::<TreeOutput<'_>>() };
        if out.error.is_some() {
            return false;
        }
        if let Err(e) = (out.check)() {
            out.error = Some(e);
            return false;
        }
        if len != 0 {
            if data.is_null() || len > out.remaining {
                out.error = Some(io::ErrorKind::InvalidData.into());
                return false;
            }
            out.remaining -= len;
            // SAFETY: the SSH provider lends a readable chunk until return.
            let bytes = unsafe { std::slice::from_raw_parts(data, len) };
            if let Err(e) = (out.emit)(bytes) {
                out.error = Some(e);
                return false;
            }
        }
        true
    }))
    .unwrap_or(false)
}
impl Drop for Lease {
    fn drop(&mut self) {
        (self.api.release)(self.id)
    }
}
#[derive(Clone)]
pub(super) struct Pipe(Arc<Lease>);
impl Pipe {
    pub fn new(id: u64, api: &'static Channels) -> Self {
        Self(Arc::new(Lease { api, id }))
    }
    pub fn same_scope(&self, other: &Self) -> bool {
        (self.0.api.same)(self.0.id, other.0.id)
    }
    pub fn scan(
        &self,
        operation: u32,
        levels: Option<u32>,
        request: &str,
        check: &dyn Fn() -> io::Result<()>,
        emit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        check()?;
        let mut out = TreeOutput {
            remaining: TREE_LIMIT,
            emit,
            check,
            error: None,
        };
        let sink = TreeSink {
            context: std::ptr::from_mut(&mut out).cast(),
            write: receive_tree,
        };
        // SAFETY: both ABIs borrow the request, lease and sink synchronously.
        let failure = if let Some(scan) = super::SCAN.get() {
            let code = unsafe {
                scan(
                    self.0.id,
                    operation,
                    levels.unwrap_or(0),
                    request.as_ptr(),
                    request.len(),
                    sink,
                )
            };
            itinavis_files::ScanFailure::from_code(code)
        } else {
            let legacy = match operation {
                SCAN_TREE if levels.is_none() => super::TREE.get(),
                SCAN_DU => super::DU.get(),
                SCAN_TEXT => super::SEARCH_TEXT.get(),
                _ => None,
            }
            .ok_or(io::ErrorKind::Unsupported)?;
            // SAFETY: the legacy sink follows the same lifetime contract.
            let complete = unsafe { legacy(self.0.id, request.as_ptr(), request.len(), sink) };
            (!complete).then_some(itinavis_files::ScanFailure::Unreported)
        };
        if let Some(error) = out.error {
            return Err(error);
        }
        check()?;
        if let Some(reason) = failure {
            return Err(io::Error::other(reason));
        }
        Ok(())
    }
    pub fn copy_stream(&self) -> io::Result<Self> {
        let id = (self.0.api.copy)(self.0.id);
        if id == 0 {
            return Err(io::ErrorKind::NotConnected.into());
        }
        Ok(Self::new(id, self.0.api))
    }
    unsafe fn poll_io(
        &self,
        op: u32,
        buf: *mut u8,
        len: usize,
        cx: &Context<'_>,
    ) -> Poll<io::Result<usize>> {
        let signal = Notification {
            token: store(cx.waker().clone()),
            notify,
        };
        // SAFETY: the installed table follows the SSH v1 contract. Only the
        // notification token survives this poll, never the caller's buffer.
        match unsafe { (self.0.api.poll)(self.0.id, op, buf, len, signal) } {
            PENDING => Poll::Pending,
            n if n <= len => Poll::Ready(Ok(n)),
            _ => Poll::Ready(Err(io::ErrorKind::BrokenPipe.into())),
        }
    }
}
impl AsyncRead for Pipe {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let bytes = buf.initialize_unfilled();
        // SAFETY: READ receives exclusive initialized storage for this poll.
        unsafe { self.poll_io(READ, bytes.as_mut_ptr(), bytes.len(), cx) }
            .map_ok(|n| buf.advance(n))
    }
}
impl AsyncWrite for Pipe {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        // SAFETY: WRITE only reads this slice, which lives until return.
        unsafe { self.poll_io(WRITE, buf.as_ptr().cast_mut(), buf.len(), cx) }
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        // SAFETY: flush has no data buffer.
        unsafe { self.poll_io(FLUSH, [].as_mut_ptr(), 0, cx) }.map_ok(|_| ())
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        // SAFETY: shutdown has no data buffer.
        unsafe { self.poll_io(SHUTDOWN, [].as_mut_ptr(), 0, cx) }.map_ok(|_| ())
    }
}
