//! Poll SSH without a second network login, blocking I/O threads, or
//! transferring Tokio objects between dynamically linked Rust runtimes.
use itinavis_fs_sdk::{get, release, store};
use itinavis_ssh_api::channel::*;
use std::{
    io,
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
