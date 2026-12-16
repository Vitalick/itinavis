//! Network service v1. Slices live only for their enclosing function call.
//! Handles are opaque and freed by the same module that allocated them.
use crate::Body;
use http::{HeaderMap, HeaderName, HeaderValue, Method, Uri};
use std::{
    ffi::c_void, fs::File, io, marker::PhantomData, panic::catch_unwind, ptr, slice, sync::Arc,
};

pub type Entry = unsafe extern "C" fn() -> *const Api;
pub type Handle = *mut c_void;
pub type Receive = unsafe extern "C" fn(Handle, u16, Slice<'_, Header<'_>>) -> bool;

/// `open` takes the per-operation timeout in milliseconds and the maximum
/// number of idle connections per host. `open` and `send` initialize one
/// non-null handle on success only. Concurrent sends may share a pool. Each
/// response is exclusively owned by its reader.
/// `send` calls `Receive` synchronously, before returning a stream.
#[repr(C)]
pub struct Api {
    pub open: unsafe extern "C" fn(u64, usize, *mut Handle) -> Status,
    pub close: unsafe extern "C" fn(Handle),
    pub send: unsafe extern "C" fn(Handle, Request<'_>, Handle, Receive, *mut Handle) -> Status,
    pub read: unsafe extern "C" fn(Handle, *mut u8, usize, *mut usize) -> Status,
    pub release: unsafe extern "C" fn(Handle),
}

/// Only fixed error categories cross the boundary. Never propagate an error
/// containing a URL, an authorization header or server-controlled text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Status(pub u32);

impl Status {
    pub const OK: Self = Self(0);
    pub const INVALID: Self = Self(1);
    pub const CONNECTION: Self = Self(2);
    pub const ABORTED: Self = Self(3);
    pub const TIMEOUT: Self = Self(4);
    pub const TRUNCATED: Self = Self(5);
    pub const UPLOAD: Self = Self(6);
    pub const UNAVAILABLE: Self = Self(7);

    pub(crate) fn check(self) -> io::Result<()> {
        use io::ErrorKind::*;
        let (kind, message) = match self {
            Self::OK => return Ok(()),
            Self::INVALID => (InvalidInput, "Invalid HTTP request"),
            Self::CONNECTION => (NotConnected, "HTTP connection or TLS verification failed"),
            Self::ABORTED => (ConnectionAborted, "HTTP request interrupted"),
            Self::TIMEOUT => (TimedOut, "HTTP request timed out"),
            Self::TRUNCATED => (UnexpectedEof, "Incomplete HTTP response"),
            Self::UPLOAD => (Other, "Could not open staged HTTP upload"),
            _ => (Other, "HTTP service unavailable"),
        };
        Err(io::Error::new(kind, message))
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Slice<'a, T> {
    data: *const T,
    len: usize,
    borrow: PhantomData<&'a [T]>,
}

impl<'a, T> From<&'a [T]> for Slice<'a, T> {
    fn from(data: &'a [T]) -> Self {
        Self {
            data: data.as_ptr(),
            len: data.len(),
            borrow: PhantomData,
        }
    }
}

impl<'a, T> Slice<'a, T> {
    fn get(self) -> &'a [T] {
        // SAFETY: constructed from a valid slice, including for zero length.
        // The lifetime prevents borrowing past the synchronous ABI call.
        unsafe { slice::from_raw_parts(self.data, self.len) }
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Header<'a> {
    name: Slice<'a, u8>,
    value: Slice<'a, u8>,
    sensitive: u8,
}

impl<'a> Header<'a> {
    pub fn encode(headers: &'a HeaderMap) -> Vec<Self> {
        headers
            .iter()
            .map(|(name, value)| Self {
                name: name.as_str().as_bytes().into(),
                value: value.as_bytes().into(),
                sensitive: value.is_sensitive().into(),
            })
            .collect()
    }

    pub(crate) fn decode(headers: Slice<'a, Self>) -> Result<HeaderMap, Status> {
        let mut result = HeaderMap::new();
        for header in headers.get() {
            let name = HeaderName::from_bytes(header.name.get()).map_err(|_| Status::INVALID)?;
            let mut value =
                HeaderValue::from_bytes(header.value.get()).map_err(|_| Status::INVALID)?;
            value.set_sensitive(header.sensitive != 0);
            result
                .try_append(name, value)
                .map_err(|_| Status::INVALID)?;
        }
        Ok(result)
    }
}

/// Move-only upload. The allocating module stays pinned by the registry and
/// is the only module that ever dereferences or frees the opaque owner.
#[repr(C)]
pub struct OwnedBytes {
    data: *const u8,
    len: usize,
    owner: Handle,
    release: Option<unsafe extern "C" fn(Handle)>,
}

// SAFETY: the owner is Send + Sync + 'static. Only shared, immutable bytes
// are exposed and the release callback works on any worker thread.
unsafe impl Send for OwnedBytes {}

impl OwnedBytes {
    pub(crate) fn new<T: AsRef<[u8]> + Send + Sync + 'static>(owner: T) -> Self {
        /// # Safety
        /// Called exactly once with the matching Arc::into_raw pointer.
        unsafe extern "C" fn release<T>(raw: Handle) {
            // SAFETY: this callback runs back in the module that created T.
            let _ = catch_unwind(|| drop(unsafe { Arc::from_raw(raw.cast::<T>()) }));
        }
        // Resolve AsRef exactly once, after the owner has a stable address.
        // An implementation can select a different slice on a later call.
        // Arc::into_raw keeps this allocation alive without moving its data.
        let owner = Arc::new(owner);
        let data = owner.as_ref().as_ref();
        Self {
            data: data.as_ptr(),
            len: data.len(),
            owner: Arc::into_raw(owner).cast_mut().cast(),
            release: Some(release::<T>),
        }
    }

    fn take(&mut self) -> Self {
        std::mem::replace(
            self,
            Self {
                data: b"".as_ptr(),
                len: 0,
                owner: ptr::null_mut(),
                release: None,
            },
        )
    }
}

impl AsRef<[u8]> for OwnedBytes {
    fn as_ref(&self) -> &[u8] {
        // SAFETY: the immutable bytes remain alive until the release callback.
        unsafe { slice::from_raw_parts(self.data, self.len) }
    }
}

impl Drop for OwnedBytes {
    fn drop(&mut self) {
        if let Some(release) = self.release {
            // SAFETY: take() clears the source slot. Only one owner remains.
            unsafe { release(self.owner) }
        }
    }
}

/// The request is move-only. Its lifetime also covers the exclusive borrow
/// of the caller's upload slot. Only decode or drop it during the send call.
#[repr(C)]
pub struct Request<'a> {
    method: Slice<'a, u8>,
    uri: Slice<'a, u8>,
    headers: Slice<'a, Header<'a>>,
    payload: Slice<'a, u8>,
    file: isize,
    owned: *mut OwnedBytes,
}

impl<'a> Request<'a> {
    pub(crate) fn borrow(
        method: &'a Method,
        uri: &'a str,
        headers: &'a [Header<'a>],
        body: &'a mut Body<'_>,
    ) -> io::Result<Self> {
        let mut request = Self {
            method: method.as_str().as_bytes().into(),
            uri: uri.as_bytes().into(),
            headers: headers.into(),
            payload: b"".as_slice().into(),
            file: -1,
            owned: ptr::null_mut(),
        };
        match body {
            Body::Bytes(data) => request.payload = (*data).into(),
            Body::Owned(owner) => request.owned = owner,
            #[cfg(unix)]
            Body::Staged(file) => request.file = std::os::fd::AsRawFd::as_raw_fd(file) as isize,
            #[cfg(windows)]
            Body::Staged(file) => {
                request.file = std::os::windows::io::AsRawHandle::as_raw_handle(file) as isize
            }
            #[cfg(not(any(unix, windows)))]
            Body::Staged(_) => return Err(io::ErrorKind::Unsupported.into()),
        }
        Ok(request)
    }

    /// Decode in the service. In particular, keep the exact signed path and
    /// query string, repeated headers and non-UTF8 header values.
    pub fn decode(self) -> Result<http::Request<Body<'a>>, Status> {
        let method = Method::from_bytes(self.method.get()).map_err(|_| Status::INVALID)?;
        let uri = Uri::try_from(self.uri.get()).map_err(|_| Status::INVALID)?;
        let body = if !self.owned.is_null() {
            // SAFETY: borrow() lends a unique slot for this synchronous call.
            // If the request fails before take(), the client frees its data.
            // After take(), the service releases it even on timeout or abort.
            Body::Owned(unsafe { &mut *self.owned }.take())
        } else if self.file == -1 {
            Body::Bytes(self.payload.get())
        } else {
            Body::Staged(self.duplicate_file().map_err(|_| Status::UPLOAD)?)
        };
        let mut request = http::Request::new(body);
        *request.method_mut() = method;
        *request.uri_mut() = uri;
        *request.headers_mut() = Header::decode(self.headers)?;
        Ok(request)
    }

    // Hyper can finish an upload asynchronously, even after response headers
    // arrive. Duplicate the native handle before returning to the caller.
    fn duplicate_file(&self) -> io::Result<File> {
        #[cfg(unix)]
        // SAFETY: borrow() retains the staging file for the duration of send.
        let file = unsafe { std::os::fd::BorrowedFd::borrow_raw(self.file as _) };
        #[cfg(windows)]
        // SAFETY: borrow() retains the staging file for the duration of send.
        let file = unsafe { std::os::windows::io::BorrowedHandle::borrow_raw(self.file as _) };
        #[cfg(any(unix, windows))]
        return file.try_clone_to_owned().map(File::from);
        #[cfg(not(any(unix, windows)))]
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_headers_keep_their_sensitive_flag() {
        let mut headers = HeaderMap::new();
        let mut auth = HeaderValue::from_static("test-signature");
        auth.set_sensitive(true);
        headers.insert("authorization", auth);
        headers.append("x-option", HeaderValue::from_static("one"));
        headers.append("x-option", HeaderValue::from_static("two"));
        let encoded = Header::encode(&headers);
        let decoded = Header::decode(encoded.as_slice().into()).unwrap();
        assert_eq!(decoded, headers);
        assert!(decoded["authorization"].is_sensitive());
        assert!(!decoded["x-option"].is_sensitive());
    }

    #[test]
    fn owned_payload_changes_hands_without_copying() {
        let bytes = Arc::<[u8]>::from([1, 2, 3]);
        let mut caller = Body::owned(bytes.clone());
        let request = Request::borrow(&Method::PUT, "http://localhost/", &[], &mut caller).unwrap();
        let decoded = request.decode().unwrap().into_body();
        let Body::Owned(owner) = decoded else {
            panic!("missing owned payload")
        };
        assert_eq!(owner.as_ref().as_ptr(), bytes.as_ptr());
        drop(caller);
        assert_eq!(Arc::strong_count(&bytes), 2);
        drop(owner);
        assert_eq!(Arc::strong_count(&bytes), 1);
    }

    #[test]
    fn inline_owner_with_a_changing_as_ref_keeps_the_first_slice() {
        use std::sync::atomic::{AtomicBool, Ordering};

        struct Switching([u8; 2], AtomicBool);
        impl AsRef<[u8]> for Switching {
            fn as_ref(&self) -> &[u8] {
                if self.1.swap(true, Ordering::Relaxed) {
                    &self.0[1..]
                } else {
                    &self.0[..1]
                }
            }
        }

        let mut caller = Body::owned(Switching([1, 2], AtomicBool::new(false)));
        let request = Request::borrow(&Method::PUT, "http://localhost/", &[], &mut caller).unwrap();
        let Body::Owned(owner) = request.decode().unwrap().into_body() else {
            panic!("missing owned payload")
        };
        drop(caller);
        assert_eq!(owner.as_ref(), &[1]);
        std::thread::spawn(move || assert_eq!(owner.as_ref(), &[1]))
            .join()
            .unwrap();
    }
}
