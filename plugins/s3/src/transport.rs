use crate::host::{Plugin, dispatch, dispatch_bytes};
use crate::{Config, Credentials, invalid, malformed};
use crate::{abi, config::endpoint};
use http::{HeaderMap, Method, Request, StatusCode};
use itinavis_network_sdk::{Body, Client as Connection, Reader};
use std::io::{self, ErrorKind, Read};
use std::sync::Arc;
use std::time::SystemTime;

pub(crate) const XML_LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Clone)]
pub struct Client(Arc<Inner>);

struct Inner {
    base: String,
    encoding: Encoding,
    config: Config,
    credentials: Credentials,
    http: Connection,
}

/// Fetch the policy once per connection. Policy callbacks only receive mask
/// indices. The HTTP transport receives the complete signed URL and headers.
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
        let http = Connection::new(config.timeout, 4)?;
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
        let mut req = builder
            .body(())
            .map_err(|_| invalid("Invalid S3 request"))?;
        self.0
            .credentials
            .sign(&mut req, &body, &self.0.config.region, SystemTime::now())?;
        let payload = if body.is_empty() {
            Body::Bytes(b"")
        } else {
            Body::owned(body)
        };
        let response = self.0.http.request(req.map(|()| payload))?;
        let (parts, body) = response.into_parts();
        let mut reply = Reply {
            headers: parts.headers,
            body,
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
    pub(crate) body: Reader,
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
