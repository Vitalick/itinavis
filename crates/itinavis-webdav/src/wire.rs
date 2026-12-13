use base64::{Engine as _, engine::general_purpose::STANDARD};
use bytes::{Buf, Bytes};
use futures_util::TryStreamExt;
use http::{HeaderValue, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full, StreamBody, combinators::UnsyncBoxBody};
use hyper::body::{Frame, Incoming};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::{
    client::legacy::{Client as HttpClient, connect::HttpConnector},
    rt::TokioExecutor,
};
use std::{
    io::{self, ErrorKind, Read, Seek},
    sync::OnceLock,
    time::Duration,
};
use tokio::runtime::{Builder, Runtime};
use tokio_util::io::ReaderStream;
use zeroize::Zeroizing;
type Body = UnsyncBoxBody<Bytes, io::Error>;

pub(super) fn invalid() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}
pub(super) fn malformed() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        "Invalid or incomplete WebDAV response",
    )
}

fn wait<T>(task: impl Future<Output = T>) -> io::Result<T> {
    static RUNTIME: OnceLock<io::Result<Runtime>> = OnceLock::new();
    if tokio::runtime::Handle::try_current().is_ok() {
        return Err(invalid());
    }
    let rt = RUNTIME
        .get_or_init(|| {
            Builder::new_multi_thread()
                .thread_name("dav-io")
                .worker_threads(2)
                .enable_all()
                .build()
        })
        .as_ref()
        .map_err(|e| io::Error::from(e.kind()))?;
    rt.block_on(async { tokio::time::timeout(Duration::from_secs(60), task).await })
        .map_err(|_| io::ErrorKind::TimedOut.into())
}

pub(super) struct Transport {
    client: HttpClient<HttpsConnector<HttpConnector>, Body>,
    auth: Option<HeaderValue>,
}

pub(super) fn body(bytes: &'static [u8]) -> Body {
    Full::new(Bytes::from_static(bytes))
        .map_err(|never| match never {})
        .boxed_unsync()
}

pub(super) fn stage(input: &mut dyn Read) -> io::Result<(u64, Body)> {
    // Do not publish before validating the entire source, including its length.
    let mut tmp = tempfile::tempfile()?;
    let size = io::copy(input, &mut tmp)?;
    tmp.rewind()?;
    let stream = ReaderStream::new(tokio::fs::File::from_std(tmp)).map_ok(Frame::data);
    Ok((size, StreamBody::new(stream).boxed_unsync()))
}

impl Transport {
    pub fn new(user: &str, password: &str) -> io::Result<Self> {
        if user.contains(':')
            || user.chars().any(char::is_control)
            || (user.is_empty() && !password.is_empty())
        {
            return Err(invalid());
        }
        let auth = if user.is_empty() {
            None
        } else {
            let clear = Zeroizing::new(format!("{user}:{password}"));
            let encoded = Zeroizing::new(STANDARD.encode(clear.as_bytes()));
            let token = Zeroizing::new(format!("Basic {}", encoded.as_str()));
            let mut value = HeaderValue::from_bytes(token.as_bytes()).map_err(|_| invalid())?;
            value.set_sensitive(true);
            Some(value)
        };
        let connector = HttpsConnectorBuilder::new()
            .with_provider_and_native_roots(rustls::crypto::ring::default_provider())?
            .https_or_http()
            .enable_http1()
            .build();
        let client = HttpClient::builder(TokioExecutor::new())
            .retry_canceled_requests(false)
            .pool_max_idle_per_host(3)
            .build(connector);
        Ok(Self { client, auth })
    }

    pub fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        payload: Body,
    ) -> io::Result<Response<Incoming>> {
        let mut req = Request::builder()
            .method(method)
            .uri(url)
            .header("Accept-Encoding", "identity");
        if let Some(auth) = &self.auth {
            req = req.header("Authorization", auth);
        }
        for &(name, val) in headers {
            req = req.header(name, val);
        }
        let req = req.body(payload).map_err(|_| invalid())?;
        let response = wait(self.client.request(req))?.map_err(|e| {
            if e.is_connect() {
                io::Error::new(
                    ErrorKind::NotConnected,
                    "HTTP connection or TLS verification failed",
                )
            } else {
                io::Error::new(ErrorKind::ConnectionAborted, "HTTP request interrupted")
            }
        })?;
        let status = response.status();
        if status.is_success()
            || (method == "PROPFIND"
                && matches!(
                    status,
                    StatusCode::MOVED_PERMANENTLY | StatusCode::PERMANENT_REDIRECT
                ))
        {
            return Ok(response);
        }
        let kind = match status {
            StatusCode::NOT_FOUND => ErrorKind::NotFound,
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::LOCKED => {
                ErrorKind::PermissionDenied
            }
            StatusCode::CONFLICT | StatusCode::PRECONDITION_FAILED => ErrorKind::AlreadyExists,
            StatusCode::METHOD_NOT_ALLOWED | StatusCode::NOT_IMPLEMENTED => ErrorKind::Unsupported,
            StatusCode::REQUEST_TIMEOUT | StatusCode::GATEWAY_TIMEOUT => ErrorKind::TimedOut,
            s if s.is_redirection() => ErrorKind::PermissionDenied,
            _ => ErrorKind::Other,
        };
        Err(io::Error::new(kind, format!("{method} returned {status}")))
    }
}

pub(super) struct Reader {
    stream: Incoming,
    pending: Bytes,
}
impl Reader {
    pub fn new(response: Response<Incoming>) -> Self {
        Self {
            stream: response.into_body(),
            pending: Bytes::new(),
        }
    }
}
impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.pending.is_empty() {
            let Some(frame) = wait(self.stream.frame())? else {
                return Ok(0);
            };
            let frame = frame.map_err(|_| io::Error::from(ErrorKind::UnexpectedEof))?;
            if let Ok(bytes) = frame.into_data() {
                self.pending = bytes;
            }
        }
        let n = self.pending.len().min(buf.len());
        self.pending.copy_to_slice(&mut buf[..n]);
        Ok(n)
    }
}
