//! One executor for all HTTP providers, with a separate connection pool per
//! client. Authentication and service-specific decisions stay with the caller.
include!("../register.rs");
itinavis_plugins::export_host_bridge!();

mod https;
use crate::https::{HttpsConnector, https_connector};
use bytes::{Buf, Bytes};
use futures_util::TryStreamExt;
use http_body_util::{BodyExt, Full, StreamBody, combinators::UnsyncBoxBody};
use hyper::body::{Frame, Incoming};
use hyper_util::{client::legacy::Client as HttpClient, rt::TokioExecutor};
use itinavis_network_sdk::{
    Body,
    abi::{Api, Handle, Header, Receive, Request, Status},
};
use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    slice,
    sync::OnceLock,
    time::Duration,
};
use tokio::runtime::{Builder, Runtime};
use tokio_util::io::ReaderStream;

type Upload = UnsyncBoxBody<Bytes, io::Error>;

struct Pool {
    client: HttpClient<HttpsConnector, Upload>,
    timeout: Duration,
}

struct Stream {
    response: Incoming,
    pending: Bytes,
    timeout: Duration,
}

fn wait<T>(limit: Duration, task: impl Future<Output = T>) -> Result<T, Status> {
    static RUNTIME: OnceLock<io::Result<Runtime>> = OnceLock::new();
    if tokio::runtime::Handle::try_current().is_ok() {
        return Err(Status::INVALID);
    }
    let runtime = RUNTIME
        .get_or_init(|| {
            Builder::new_multi_thread()
                .thread_name("itinavis-http")
                .worker_threads(2)
                .enable_all()
                .build()
        })
        .as_ref()
        .map_err(|_| Status::UNAVAILABLE)?;
    runtime
        .block_on(async { tokio::time::timeout(limit, task).await })
        .map_err(|_| Status::TIMEOUT)
}

fn upload(body: Body<'_>) -> Upload {
    let data = match body {
        Body::Bytes(data) => Bytes::copy_from_slice(data),
        Body::Owned(owner) => Bytes::from_owner(owner),
        Body::Staged(file) => {
            let stream = ReaderStream::new(tokio::fs::File::from_std(file)).map_ok(Frame::data);
            return StreamBody::new(stream).boxed_unsync();
        }
    };
    Full::new(data)
        .map_err(|never| match never {})
        .boxed_unsync()
}

impl Stream {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Status> {
        while self.pending.is_empty() {
            let Some(frame) = wait(self.timeout, self.response.frame())? else {
                return Ok(0);
            };
            if let Ok(bytes) = frame.map_err(|_| Status::TRUNCATED)?.into_data() {
                self.pending = bytes;
            }
        }
        let count = self.pending.len().min(buf.len());
        self.pending.copy_to_slice(&mut buf[..count]);
        Ok(count)
    }
}

fn guarded(operation: impl FnOnce() -> Result<(), Status>) -> Status {
    match catch_unwind(AssertUnwindSafe(operation)) {
        Ok(Ok(())) => Status::OK,
        Ok(Err(status)) => status,
        Err(_) => Status::UNAVAILABLE,
    }
}

/// # Safety
/// `out` must point at one writable pool handle.
unsafe extern "C" fn open(timeout_ms: u64, idle: usize, out: *mut Handle) -> Status {
    guarded(|| {
        let connector = https_connector();
        let client = HttpClient::builder(TokioExecutor::new())
            .retry_canceled_requests(false)
            .pool_max_idle_per_host(idle)
            .build(connector);
        let pool = Pool {
            client,
            timeout: Duration::from_millis(timeout_ms),
        };
        // SAFETY: the SDK provides storage for a new pool handle.
        unsafe { out.write(Box::into_raw(Box::new(pool)).cast()) }
        Ok(())
    })
}

/// # Safety
/// The pool and request data must remain valid during this call. `receive`
/// accepts a temporary header array and does not retain its elements. `out`
/// points to one writable stream handle.
unsafe extern "C" fn send(
    pool: Handle,
    request: Request<'_>,
    context: Handle,
    receive: Receive,
    out: *mut Handle,
) -> Status {
    guarded(|| {
        // SAFETY: the SDK holds a shared borrow of this pool for the call.
        let pool = unsafe { &*pool.cast::<Pool>() };
        let request = request.decode()?.map(upload);
        let response = wait(pool.timeout, pool.client.request(request))?.map_err(|e| {
            if e.is_connect() {
                Status::CONNECTION
            } else {
                Status::ABORTED
            }
        })?;
        let (head, response) = response.into_parts();
        let headers = Header::encode(&head.headers);
        // SAFETY: the context is caller-owned. All borrowed fields remain
        // alive until the synchronous callback returns.
        if !unsafe { receive(context, head.status.as_u16(), headers.as_slice().into()) } {
            return Err(Status::ABORTED);
        }
        let stream = Stream {
            response,
            pending: Bytes::new(),
            timeout: pool.timeout,
        };
        // SAFETY: the SDK provides storage for one stream handle.
        unsafe { out.write(Box::into_raw(Box::new(stream)).cast()) }
        Ok(())
    })
}

/// # Safety
/// `stream` is exclusively borrowed. `buf` holds `len` initialized, writable
/// bytes, distinct from the writable result slot.
unsafe extern "C" fn read(stream: Handle, buf: *mut u8, len: usize, out: *mut usize) -> Status {
    guarded(|| {
        // SAFETY: the SDK holds exclusive borrows of both for this call.
        let stream = unsafe { &mut *stream.cast::<Stream>() };
        // SAFETY: the caller lends exactly len initialized bytes.
        let buffer = unsafe { slice::from_raw_parts_mut(buf, len) };
        let n = stream.read(buffer)?;
        // SAFETY: out points at the SDK's byte count slot.
        unsafe { out.write(n) }
        Ok(())
    })
}

/// # Safety
/// Consumes one live pool handle once all requests have returned.
unsafe extern "C" fn close(pool: Handle) {
    // SAFETY: paired with the Box::into_raw in open.
    let _ = catch_unwind(|| drop(unsafe { Box::from_raw(pool.cast::<Pool>()) }));
}

/// # Safety
/// Consumes one live stream handle once all reads have returned.
unsafe extern "C" fn release(stream: Handle) {
    // SAFETY: paired with the Box::into_raw in send.
    let _ = catch_unwind(|| drop(unsafe { Box::from_raw(stream.cast::<Stream>()) }));
}

#[unsafe(no_mangle)]
pub extern "C" fn itinavis_network_v1() -> *const Api {
    static API: Api = Api {
        open,
        close,
        send,
        read,
        release,
    };
    &API
}
