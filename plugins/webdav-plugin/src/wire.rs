use base64::{Engine as _, engine::general_purpose::STANDARD};
use http::{HeaderValue, Request, Response, StatusCode};
use itinavis_network_sdk::{Body, Client, Reader};
use std::{
    io::{self, ErrorKind, Read, Seek},
    time::Duration,
};
use zeroize::Zeroizing;

pub(super) fn invalid() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}
pub(super) fn malformed() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        "Invalid or incomplete WebDAV response",
    )
}

pub(super) struct Transport {
    client: Client,
    auth: Option<HeaderValue>,
}

pub(super) fn body(bytes: &[u8]) -> Body<'_> {
    Body::Bytes(bytes)
}

pub(super) fn stage(input: &mut dyn Read) -> io::Result<(u64, Body<'static>)> {
    // Do not publish before validating the entire source, including its length.
    let mut tmp = tempfile::tempfile()?;
    let size = io::copy(input, &mut tmp)?;
    tmp.rewind()?;
    Ok((size, Body::Staged(tmp)))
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
        let client = Client::new(Duration::from_secs(60), 3)?;
        Ok(Self { client, auth })
    }

    pub fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        payload: Body<'_>,
    ) -> io::Result<Response<Reader>> {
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
        let response = self.client.request(req)?;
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
