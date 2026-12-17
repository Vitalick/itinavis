use super::{Connection, Mutex, get, store};
use itinavis_ssh::FileChannel;
use itinavis_ssh_api::channel::*;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
};
use tokio::io::ReadBuf;

struct Source {
    connection: Connection,
    stream: Mutex<Option<itinavis_ssh::Stream>>,
    elevated: bool,
}
impl Drop for Source {
    fn drop(&mut self) {
        // russh schedules CHANNEL_CLOSE on the transport's runtime even
        // when the final reference is released by an SFTP worker.
        let _entered = self.connection.enter_runtime();
        drop(
            self.stream
                .get_mut()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
        );
    }
}
pub(super) fn publish(c: FileChannel) -> Stream {
    let endpoint = c.connection.endpoint().clone();
    let id = store(Source {
        connection: c.connection,
        stream: Mutex::new(Some(c.stream)),
        elevated: c.elevated,
    });
    Stream {
        id,
        endpoint,
        elevated: c.elevated,
        password: c.password,
    }
}

struct Signal(Notification);
impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref()
    }
    fn wake_by_ref(self: &Arc<Self>) {
        (self.0.notify)(self.0.token, false)
    }
}
impl Drop for Signal {
    fn drop(&mut self) {
        (self.0.notify)(self.0.token, true)
    }
}

unsafe extern "C" fn poll(
    id: u64,
    op: u32,
    buf: *mut u8,
    len: usize,
    notify: Notification,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        let waker = Waker::from(Arc::new(Signal(notify)));
        let mut cx = Context::from_waker(&waker);
        let Ok(src) = get::<Source>(id) else {
            return FAILED;
        };
        if len > isize::MAX as usize || buf.is_null() {
            return FAILED;
        }
        let Ok(mut stream) = src.stream.lock() else {
            return FAILED;
        };
        let Some(stream) = stream.as_deref_mut() else {
            return FAILED;
        };
        let _entered = src.connection.enter_runtime();
        let io = Pin::new(stream);
        let polled = match op {
            READ => {
                // SAFETY: READ lends an initialized exclusive buffer until return.
                let mut dst = ReadBuf::new(unsafe { std::slice::from_raw_parts_mut(buf, len) });
                io.poll_read(&mut cx, &mut dst)
                    .map_ok(|_| dst.filled().len())
            }
            // SAFETY: WRITE lends an immutable buffer until return.
            WRITE => io.poll_write(&mut cx, unsafe { std::slice::from_raw_parts(buf, len) }),
            FLUSH => io.poll_flush(&mut cx).map_ok(|_| 0),
            SHUTDOWN => io.poll_shutdown(&mut cx).map_ok(|_| 0),
            _ => return FAILED,
        };
        match polled {
            Poll::Ready(Ok(n)) => n,
            Poll::Ready(Err(_)) => FAILED,
            Poll::Pending => PENDING,
        }
    }))
    .unwrap_or(FAILED)
}

extern "C" fn same(a: u64, b: u64) -> bool {
    match (get::<Source>(a), get::<Source>(b)) {
        (Ok(a), Ok(b)) => a.connection.same_scope(&b.connection),
        _ => false,
    }
}
extern "C" fn copy(id: u64) -> u64 {
    catch_unwind(|| {
        let src = get::<Source>(id).ok()?;
        let stream = src.connection.copy_stream().ok()?;
        Some(store(Source {
            connection: src.connection.clone(),
            stream: Mutex::new(Some(stream)),
            elevated: src.elevated,
        }))
    })
    .ok()
    .flatten()
    .unwrap_or_default()
}
extern "C" fn release(id: u64) {
    itinavis_fs_sdk::release(id)
}

#[unsafe(no_mangle)]
pub extern "C" fn itinavis_ssh_channels_v1() -> Channels {
    Channels {
        poll,
        same,
        copy,
        release,
    }
}

/// # Safety
/// The caller lends a readable UTF-8 path and a valid synchronous callback
/// with exclusive access to its context for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_ssh_tree_v1(
    id: u64,
    path: *const u8,
    len: usize,
    sink: TreeSink,
) -> bool {
    // SAFETY: called with the same borrowed input and sink as the export.
    unsafe { scan(id, path, len, sink, Scan::Tree) }
}

/// # Safety
/// The path and sink must obey the same lifetime rules as itinavis_ssh_tree_v1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_ssh_du_v1(
    id: u64,
    path: *const u8,
    len: usize,
    sink: TreeSink,
) -> bool {
    // SAFETY: the inputs are borrowed only for this call.
    unsafe { scan(id, path, len, sink, Scan::Du) }
}

/// # Safety
/// The caller lends a readable UTF-8 request and an exclusive synchronous
/// callback context for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn itinavis_ssh_search_text_v1(
    id: u64,
    request: *const u8,
    len: usize,
    sink: TreeSink,
) -> bool {
    // SAFETY: called with the same borrowed input and sink as the export.
    unsafe { scan(id, request, len, sink, Scan::Search) }
}

enum Scan {
    Tree,
    Du,
    Search,
}

unsafe fn scan(id: u64, data: *const u8, len: usize, sink: TreeSink, mode: Scan) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(src) = get::<Source>(id) else {
            return false;
        };
        // Never substitute a non-elevated shell for the sudo SFTP view.
        let limit = if matches!(mode, Scan::Search) {
            SEARCH_LIMIT
        } else {
            TREE_PATH_LIMIT
        };
        if src.elevated || data.is_null() || len > limit {
            return false;
        }
        // SAFETY: the caller keeps the request borrowed through this call.
        let Ok(request) = str::from_utf8(unsafe { std::slice::from_raw_parts(data, len) }) else {
            return false;
        };
        let emit = |data: &[u8]| {
            // SAFETY: emit is called serially on this thread, never retained.
            if unsafe { (sink.write)(sink.context, data.as_ptr(), data.len()) } {
                Ok(())
            } else {
                Err(std::io::ErrorKind::Interrupted.into())
            }
        };
        let check = || emit(&[]);
        match mode {
            Scan::Tree => src.connection.stream_tree(request, &check, emit),
            Scan::Du => src.connection.stream_du(request, &check, emit),
            Scan::Search => src.connection.stream_search(request, &check, emit),
        }
        .is_ok()
    }))
    .unwrap_or(false)
}
