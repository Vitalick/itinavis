use crate::{Config, Credentials, invalid, malformed};
#[path = "../../../sdk/native/s3.rs"]
mod abi;
use bytes::Bytes;
use http::{HeaderMap, Method, Request, StatusCode, Uri};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::{Client as HttpClient, connect::HttpConnector};
use hyper_util::rt::TokioExecutor;
use itinavis_plugins::{Plugin, dispatch, dispatch_bytes};
use std::io::{self, ErrorKind, Read};
use std::net::IpAddr;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};
use tokio::runtime::{Builder, Runtime};

pub(crate) const XML_LIMIT: u64 = 8 * 1024 * 1024;
type Connection = HttpClient<HttpsConnector<HttpConnector>, Full<Bytes>>;

#[derive(Clone)]
pub struct Client(Arc<Inner>);

struct Inner {
    base: String,
    encoding: Encoding,
    config: Config,
    credentials: Credentials,
    http: Connection,
}

/// Use a shared I/O executor. The calling thread is a file worker, not a Tokio task.
fn wait<T>(limit: Duration, future: impl Future<Output = T>) -> io::Result<T> {
    static EXECUTOR: OnceLock<io::Result<Runtime>> = OnceLock::new();
    if tokio::runtime::Handle::try_current().is_ok() {
        return Err(invalid("Use an S3 client from a blocking file worker"));
    }
    let runtime = EXECUTOR
        .get_or_init(|| {
            Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("s3-io")
                .enable_all()
                .build()
        })
        .as_ref()
        .map_err(|e| io::Error::new(e.kind(), "Could not start S3 I/O"))?;
    runtime
        .block_on(async { tokio::time::timeout(limit, future).await })
        .map_err(|_| io::Error::new(ErrorKind::TimedOut, "S3 request timed out"))
}

impl Config {
    pub fn validate_account(&self) -> io::Result<()> {
        self.validate_profile(true)
    }

    /// Validate addressing and transport policy without reading credentials or performing I/O.
    pub fn validate(&self) -> io::Result<()> {
        self.validate_profile(false)
    }

    fn validate_profile(&self, account: bool) -> io::Result<()> {
        let result = if itinavis_plugins::enabled(Plugin::S3) {
            endpoint(self, account)
        } else {
            // Catalogs must remain readable after a provider is uninstalled.
            origin(self, account, |op, input| {
                Ok(abi::standard_addressing(op, input))
            })
        };
        result.map(|_| ())
    }
}

fn endpoint(cfg: &Config, account: bool) -> io::Result<String> {
    origin(cfg, account, |op, input| {
        dispatch_bytes(Plugin::S3, op, input)
    })
}

fn origin(
    cfg: &Config,
    account: bool,
    policy: impl Fn(u32, &[u8]) -> io::Result<u64>,
) -> io::Result<String> {
    let suffix = match policy(abi::REGION, cfg.region.as_bytes())? {
        abi::GLOBAL => "amazonaws.com",
        abi::CHINA => "amazonaws.com.cn",
        _ => return Err(invalid("Invalid S3 bucket or region")),
    };
    let dns_bucket = if account {
        false
    } else {
        match policy(abi::BUCKET, cfg.bucket.as_bytes())? {
            abi::DNS_COMPATIBLE => true,
            abi::PATH_ONLY => false,
            _ => return Err(invalid("Invalid S3 bucket or region")),
        }
    };
    if cfg.timeout.is_zero() || cfg.timeout > Duration::from_secs(86_400) {
        return Err(invalid("Invalid S3 timeout"));
    }
    let raw = if cfg.endpoint.is_empty() {
        format!("https://s3.{}.{suffix}", cfg.region)
    } else {
        cfg.endpoint.clone()
    };
    let uri = raw
        .parse::<Uri>()
        .map_err(|_| invalid("Invalid S3 endpoint"))?;
    let scheme = uri
        .scheme_str()
        .ok_or_else(|| invalid("Missing S3 endpoint scheme"))?;
    let host = uri
        .host()
        .ok_or_else(|| invalid("Missing S3 endpoint host"))?;
    let authority = uri
        .authority()
        .ok_or_else(|| invalid("Missing S3 endpoint authority"))?;
    let ip = host.trim_matches(['[', ']']).parse::<IpAddr>().ok();
    let local = host.eq_ignore_ascii_case("localhost") || ip.is_some_and(|p| p.is_loopback());
    if host.is_empty()
        || raw.contains(['@', '#', '?', '\\'])
        || uri.path() != "/"
        || !matches!(scheme, "http" | "https")
        || (scheme == "http" && !local)
        || (authority.as_str().len() > host.len() && uri.port_u16().is_none())
    {
        return Err(invalid(
            "Expected an HTTPS S3 origin without user, path, query or fragment",
        ));
    }
    if account {
        Ok(format!("{scheme}://{authority}/"))
    } else if cfg.path_style {
        Ok(format!("{scheme}://{authority}/{}/", cfg.bucket))
    } else if ip.is_some() || !dns_bucket {
        Err(invalid(
            "Use path-style addressing for this S3 endpoint or bucket",
        ))
    } else {
        Ok(format!("{scheme}://{}.{authority}/", cfg.bucket))
    }
}

/// Fetch the complete policy once per connection. Never call into the DLL
/// per byte or pass object names, query tokens or signed URLs to it.
struct Encoding {
    key: [u64; 2],
    query: [u64; 2],
}

impl Encoding {
    fn load() -> io::Result<Self> {
        fn table(op: u32) -> io::Result<[u64; 2]> {
            let mask = [dispatch(Plugin::S3, op, 0)?, dispatch(Plugin::S3, op, 1)?];
            if mask.contains(&0) {
                return Err(malformed("Missing S3 URL encoding policy"));
            }
            Ok(mask)
        }
        Ok(Self {
            key: table(abi::KEY_CHARS)?,
            query: table(abi::QUERY_CHARS)?,
        })
    }

    fn encode(&self, value: &str, path: bool) -> String {
        let table = if path { &self.key } else { &self.query };
        const HEX: &[u8] = b"0123456789ABCDEF";
        let mut out = String::with_capacity(value.len());
        for byte in value.bytes() {
            if byte.is_ascii() && table[usize::from(byte >> 6)] & (1_u64 << (byte & 63)) != 0 {
                out.push(char::from(byte));
            } else {
                out.push('%');
                out.push(char::from(HEX[usize::from(byte >> 4)]));
                out.push(char::from(HEX[usize::from(byte & 15)]));
            }
        }
        out
    }
}

impl Client {
    pub(crate) fn encode(&self, value: &str, path: bool) -> String {
        self.0.encoding.encode(value, path)
    }

    /// Construct a client without connecting or listing any buckets.
    pub fn new(config: Config, credentials: Credentials) -> io::Result<Self> {
        Self::build(config, credentials, false)
    }

    pub(crate) fn build(
        config: Config,
        credentials: Credentials,
        account: bool,
    ) -> io::Result<Self> {
        let base = endpoint(&config, account)?;
        let connector = HttpsConnectorBuilder::new()
            .with_provider_and_native_roots(rustls::crypto::ring::default_provider())?
            .https_or_http()
            .enable_http1()
            .build();
        let http = HttpClient::builder(TokioExecutor::new())
            .retry_canceled_requests(false)
            .pool_max_idle_per_host(4)
            .build(connector);
        Ok(Self(Arc::new(Inner {
            base,
            encoding: Encoding::load()?,
            config,
            credentials,
            http,
        })))
    }

    pub fn bucket(&self) -> &str {
        &self.0.config.bucket
    }

    pub fn is_read_only(&self) -> bool {
        self.0.config.read_only || self.0.credentials.is_anonymous()
    }

    pub(crate) fn require_write(&self) -> io::Result<()> {
        if self.is_read_only() {
            Err(io::Error::new(
                ErrorKind::PermissionDenied,
                "Read-only S3 connection",
            ))
        } else {
            Ok(())
        }
    }

    pub(crate) fn request(
        &self,
        method: Method,
        key: &str,
        query: &[(&str, &str)],
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> io::Result<Reply> {
        if !matches!(method, Method::GET | Method::HEAD) {
            self.require_write()?;
        }
        let mut uri = self.0.base.clone();
        uri.push_str(&self.encode(key, true));
        for (i, (name, value)) in query.iter().enumerate() {
            uri.push(if i == 0 { '?' } else { '&' });
            uri.push_str(&self.encode(name, false));
            uri.push('=');
            uri.push_str(&self.encode(value, false));
        }
        let mut builder = Request::builder().method(method.clone()).uri(uri);
        if matches!(method, Method::PUT | Method::POST) {
            builder = builder.header("content-length", body.len());
        }
        for &(name, value) in headers {
            builder = builder.header(name, value);
        }
        let body = Bytes::from(body);
        let mut req = builder
            .body(Full::new(body.clone()))
            .map_err(|_| invalid("Invalid S3 request"))?;
        self.0
            .credentials
            .sign(&mut req, &body, &self.0.config.region, SystemTime::now())?;
        let limit = self.0.config.timeout;
        let response = wait(limit, self.0.http.request(req))?.map_err(|e| {
            if e.is_connect() {
                io::Error::new(
                    ErrorKind::NotConnected,
                    "S3 connection or TLS verification failed",
                )
            } else {
                io::Error::other("S3 response was interrupted")
            }
        })?;
        let (parts, stream) = response.into_parts();
        let mut reply = Reply {
            headers: parts.headers,
            body: Body {
                stream,
                limit,
                current: Bytes::new(),
            },
        };
        let op = match method {
            Method::DELETE => abi::DELETE_STATUS,
            Method::GET if headers.iter().any(|(k, _)| *k == "range") => abi::RANGE_STATUS,
            _ => abi::STATUS,
        };
        let outcome = dispatch(Plugin::S3, op, parts.status.as_u16().into())?;
        if !parts.status.is_success() || outcome != abi::SUCCESS {
            return Err(reply.failure(parts.status, outcome));
        }
        Ok(reply)
    }
}

pub(crate) struct Reply {
    pub(crate) headers: HeaderMap,
    pub(crate) body: Body,
}

impl Reply {
    pub(crate) fn text(self) -> io::Result<Vec<u8>> {
        let mut bytes = vec![];
        self.body.take(XML_LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > XML_LIMIT {
            return Err(malformed("S3 response too large"));
        }
        Ok(bytes)
    }

    pub(crate) fn empty(self) -> io::Result<()> {
        if self.text()?.is_empty() {
            Ok(())
        } else {
            Err(malformed("S3 operation returned an unexpected message"))
        }
    }

    fn failure(&mut self, status: StatusCode, outcome: u64) -> io::Error {
        // Never echo raw service text, request URIs or signing information.
        let mut body = Vec::new();
        let _ = self.body.by_ref().take(16384).read_to_end(&mut body);
        let class = match dispatch_bytes(Plugin::S3, abi::XML_ERROR, &body) {
            Ok(0) => outcome,
            Ok(specific) => specific,
            Err(error) => return error,
        };
        let (kind, message) = match class {
            abi::EXPIRED_TOKEN => (ErrorKind::PermissionDenied, "S3 session token expired"),
            abi::SIGNATURE => (ErrorKind::PermissionDenied, "S3 signature mismatch"),
            abi::WRONG_REGION => (
                ErrorKind::InvalidInput,
                "Check S3 region and endpoint, redirects are disabled",
            ),
            abi::DENIED => (ErrorKind::PermissionDenied, "S3 access denied"),
            abi::MISSING => (ErrorKind::NotFound, "S3 object or bucket not found"),
            abi::UNSUPPORTED => (ErrorKind::Unsupported, "S3 method unsupported"),
            abi::PRECONDITION => (
                ErrorKind::AlreadyExists,
                "S3 conditional operation rejected",
            ),
            abi::TIMEOUT => (ErrorKind::TimedOut, "S3 operation timed out"),
            abi::RANGE => (ErrorKind::InvalidInput, "S3 range out of bounds"),
            abi::BUSY => (ErrorKind::WouldBlock, "S3 service busy"),
            _ => (ErrorKind::InvalidData, "Unexpected S3 response"),
        };
        io::Error::new(kind, format!("{message} (HTTP {})", status.as_u16()))
    }
}

pub(crate) struct Body {
    stream: Incoming,
    limit: Duration,
    current: Bytes,
}

impl Read for Body {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        while self.current.is_empty() {
            let Some(frame) = wait(self.limit, self.stream.frame())? else {
                return Ok(0);
            };
            if let Ok(data) = frame
                .map_err(|_| io::Error::new(ErrorKind::UnexpectedEof, "Incomplete S3 response"))?
                .into_data()
            {
                self.current = data;
            }
        }
        let len = out.len().min(self.current.len());
        out[..len].copy_from_slice(&self.current.split_to(len));
        Ok(len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_selects_region_and_addressing_without_weakening_tls() {
        let mut cfg = Config {
            region: "cn-north-1".into(),
            bucket: "my-data".into(),
            ..Default::default()
        };
        assert_eq!(
            endpoint(&cfg, false).unwrap(),
            "https://my-data.s3.cn-north-1.amazonaws.com.cn/"
        );
        cfg.bucket = "My_Data".into();
        assert!(endpoint(&cfg, false).is_err());
        cfg.path_style = true;
        assert_eq!(
            endpoint(&cfg, false).unwrap(),
            "https://s3.cn-north-1.amazonaws.com.cn/My_Data/"
        );
        cfg.endpoint = "http://example.org".into();
        assert!(endpoint(&cfg, false).is_err());
        cfg.endpoint.clear();
        cfg.bucket = "a..b".into();
        assert!(endpoint(&cfg, false).is_err());
        cfg.region = "us/one".into();
        assert!(endpoint(&cfg, true).is_err());
    }

    #[test]
    fn module_preserves_exact_keys_and_separates_query_values() {
        let encoding = Encoding::load().unwrap();
        let input = "a/../я//~._- %2F?&=+";
        assert_eq!(
            encoding.encode(input, true),
            "a/../%D1%8F//~._-%20%252F%3F%26%3D%2B"
        );
        assert_eq!(
            encoding.encode(input, false),
            "a%2F..%2F%D1%8F%2F%2F~._-%20%252F%3F%26%3D%2B"
        );
    }

    #[test]
    fn module_interprets_http_outcomes_by_operation() {
        for (operation, status, expected) in [
            (abi::STATUS, 200, abi::SUCCESS),
            (abi::STATUS, 204, 0),
            (abi::DELETE_STATUS, 204, abi::SUCCESS),
            (abi::RANGE_STATUS, 200, 0),
            (abi::RANGE_STATUS, 206, abi::SUCCESS),
            (abi::STATUS, 412, abi::PRECONDITION),
            (abi::STATUS, 503, abi::BUSY),
        ] {
            assert_eq!(dispatch(Plugin::S3, operation, status).unwrap(), expected);
        }
        assert_eq!(
            dispatch_bytes(
                Plugin::S3,
                abi::XML_ERROR,
                b"<Error><Code>ExpiredToken</Code></Error>"
            )
            .unwrap(),
            abi::EXPIRED_TOKEN
        );
    }
}
