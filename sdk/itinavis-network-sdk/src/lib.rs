//! Blocking HTTP/1.1 client for file workers. The network service owns the
//! executor, connections and response streams. The caller owns its credentials,
//! request signing, status handling and redirect policy.
pub mod abi;

use abi::{Api, Handle, Header, Slice};
use http::{Request, Response, StatusCode, Version};
use itinavis_plugins::{Plugin, service_symbol};
use std::{
    fs::File,
    io::{self, Read},
    panic::catch_unwind,
    ptr,
    time::Duration,
};

/// A pre-signed byte payload or a temporary file positioned for streaming.
pub enum Body<'a> {
    Bytes(&'a [u8]),
    Owned(abi::OwnedBytes),
    Staged(File),
}

impl Body<'static> {
    /// Share a large, immutable upload without copying the data into the
    /// service's allocator. Its destructor may run on a network worker.
    pub fn owned(owner: impl AsRef<[u8]> + Send + Sync + 'static) -> Self {
        Self::Owned(abi::OwnedBytes::new(owner))
    }
}

pub struct Client {
    api: &'static Api,
    pool: Handle,
}

// SAFETY: the service permits simultaneous requests on the same pool from
// multiple file workers. The last borrow ends before Drop releases the pool.
unsafe impl Send for Client {}
// SAFETY: only immutable pool access is exposed while Client is shared.
unsafe impl Sync for Client {}

impl Client {
    pub fn new(timeout: Duration, max_idle_per_host: usize) -> io::Result<Self> {
        // SAFETY: the host pins the active service and v1 names this exact ABI.
        let entry =
            unsafe { service_symbol::<abi::Entry>(Plugin::Network, b"itinavis_network_v1\0") }
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::Unsupported, "Network plugin unavailable")
                })?;
        // SAFETY: the entry point returns a process-lifetime table.
        let api = unsafe { entry().as_ref() }.ok_or(io::ErrorKind::Unsupported)?;
        Self::open(api, timeout, max_idle_per_host)
    }

    fn open(api: &'static Api, timeout: Duration, max_idle_per_host: usize) -> io::Result<Self> {
        let millis = timeout
            .as_nanos()
            .div_ceil(1_000_000)
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        let mut pool = ptr::null_mut();
        // SAFETY: the service initializes one opaque handle on success.
        unsafe { (api.open)(millis, max_idle_per_host, &mut pool) }.check()?;
        if pool.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self { api, pool })
    }

    /// Send exactly once, with no redirects or automatic retries.
    pub fn request(&self, request: Request<Body<'_>>) -> io::Result<Response<Reader>> {
        if request.version() != Version::HTTP_11 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let (parts, mut body) = request.into_parts();
        let uri = parts.uri.to_string();
        let headers = Header::encode(&parts.headers);
        let wire = abi::Request::borrow(&parts.method, &uri, &headers, &mut body)?;
        let mut head = Response::new(());
        let mut stream = ptr::null_mut();
        // SAFETY: all borrowed data lives until send returns. A retained
        // upload is owned by the service or uses a duplicate file handle.
        unsafe {
            (self.api.send)(
                self.pool,
                wire,
                ptr::from_mut(&mut head).cast(),
                receive,
                &mut stream,
            )
        }
        .check()?;
        if stream.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(head.map(|()| Reader {
            api: self.api,
            stream,
        }))
    }
}

/// # Safety
/// `out` exclusively borrows the response head until this callback returns.
unsafe extern "C" fn receive(out: Handle, status: u16, headers: Slice<'_, Header<'_>>) -> bool {
    catch_unwind(|| {
        let Ok(status) = StatusCode::from_u16(status) else {
            return false;
        };
        let Ok(headers) = Header::decode(headers) else {
            return false;
        };
        // SAFETY: out points at the local head in Client::request.
        let head = unsafe { &mut *out.cast::<Response<()>>() };
        *head.status_mut() = status;
        *head.headers_mut() = headers;
        true
    })
    .unwrap_or(false)
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: exactly one matching release in the allocating module.
        unsafe { (self.api.close)(self.pool) }
    }
}

/// A response can outlive its client. Dropping early cancels further reads.
pub struct Reader {
    api: &'static Api,
    stream: Handle,
}

// SAFETY: the provider stream is movable and only accessed via &mut self.
unsafe impl Send for Reader {}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut count = 0;
        // SAFETY: exclusive stream and buffer access until the call returns.
        unsafe { (self.api.read)(self.stream, buf.as_mut_ptr(), buf.len(), &mut count) }.check()?;
        if count > buf.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(count)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: exactly one matching release in the allocating module.
        unsafe { (self.api.release)(self.stream) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::Status;
    use std::sync::Arc;

    // Simulate an incompatible module reporting success without initializing
    // its output handles or taking ownership of the request body.
    extern "C" fn open(_: u64, _: usize, _: *mut Handle) -> Status {
        Status::OK
    }
    extern "C" fn send(
        _: Handle,
        _: abi::Request<'_>,
        _: Handle,
        _: abi::Receive,
        _: *mut Handle,
    ) -> Status {
        Status::OK
    }
    extern "C" fn read(_: Handle, _: *mut u8, _: usize, _: *mut usize) -> Status {
        Status::INVALID
    }
    extern "C" fn close(_: Handle) {}
    static API: Api = Api {
        open,
        send,
        read,
        close,
        release: close,
    };

    #[test]
    fn null_handles_are_rejected_and_unclaimed_uploads_released() {
        let error = Client::open(&API, Duration::from_secs(5), 1).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);

        let client = Client {
            api: &API,
            pool: ptr::dangling_mut(),
        };
        let bytes = Arc::<[u8]>::from([1, 2, 3]);
        let req = Request::put("http://localhost/")
            .body(Body::owned(bytes.clone()))
            .unwrap();
        let error = client.request(req).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(Arc::strong_count(&bytes), 1);
    }
}
