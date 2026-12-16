//! HTTP/1 connector. The plugin owns the Tokio socket. Host TLS sees only
//! synchronous borrows of it, never a Tokio runtime, task or Rust vtable.
use http::Uri;
use hyper_util::{
    client::legacy::connect::{Connected, Connection, HttpConnector},
    rt::TokioIo,
};
use itinavis_tls_sdk::{Config, Session};
use std::{
    future::{Future, poll_fn},
    io::{self, ErrorKind, Read, Write},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, ready},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
};
use tower_service::Service;

#[derive(Clone)]
pub struct HttpsConnector {
    tcp: HttpConnector,
    config: Result<Config, Arc<io::Error>>,
}

pub fn https_connector() -> HttpsConnector {
    let mut tcp = HttpConnector::new();
    tcp.enforce_http(false);
    // Missing trust roots must not break plain HTTP. For HTTPS the error
    // is returned before connecting, with no plaintext fallback.
    HttpsConnector {
        tcp,
        config: Config::new().map_err(Arc::new),
    }
}

impl Service<Uri> for HttpsConnector {
    type Response = TokioIo<Socket>;
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = io::Result<Self::Response>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.tcp.poll_ready(cx).map_err(io::Error::other)
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let session = match (uri.scheme_str(), uri.host()) {
            (Some("https"), Some(host)) => self
                .config
                .as_ref()
                .map_err(|e| io::Error::new(e.kind(), e.clone()))
                .and_then(|config| config.session(host.trim_matches(['[', ']'])))
                .map(Some),
            (Some("http"), Some(_)) => Ok(None),
            _ => Err(io::Error::new(
                ErrorKind::InvalidInput,
                "expected HTTP or HTTPS URI",
            )),
        };
        let connect = self.tcp.call(uri);
        Box::pin(async move {
            let mut session = session?;
            let mut tcp = connect.await.map_err(io::Error::other)?.into_inner();
            if let Some(tls) = &mut session {
                poll_fn(|cx| poll_io(tls.handshake(&mut PollIo { tcp: &mut tcp, cx }))).await?;
            }
            Ok(TokioIo::new(Socket { tcp, session }))
        })
    }
}

pub struct Socket {
    tcp: TcpStream,
    session: Option<Session>,
}

impl Connection for Socket {
    fn connected(&self) -> Connected {
        self.tcp.connected()
    }
}

// A Pending socket poll registers the current task's waker before the
// host receives WouldBlock. No thread blocks waiting on another runtime.
struct PollIo<'a, 'b> {
    tcp: &'a mut TcpStream,
    cx: &'a mut Context<'b>,
}

fn try_io<T>(poll: Poll<io::Result<T>>) -> io::Result<T> {
    match poll {
        Poll::Ready(value) => value,
        Poll::Pending => Err(ErrorKind::WouldBlock.into()),
    }
}

fn poll_io<T>(value: io::Result<T>) -> Poll<io::Result<T>> {
    match value {
        Err(err) if err.kind() == ErrorKind::WouldBlock => Poll::Pending,
        value => Poll::Ready(value),
    }
}

impl Read for PollIo<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut read = ReadBuf::new(buf);
        try_io(Pin::new(&mut *self.tcp).poll_read(self.cx, &mut read))?;
        Ok(read.filled().len())
    }
}

impl Write for PollIo<'_, '_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        try_io(Pin::new(&mut *self.tcp).poll_write(self.cx, buf))
    }

    fn flush(&mut self) -> io::Result<()> {
        try_io(Pin::new(&mut *self.tcp).poll_flush(self.cx))
    }
}

impl AsyncRead for Socket {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let Self { tcp, session } = self.get_mut();
        let Some(tls) = session else {
            return Pin::new(tcp).poll_read(cx, buf);
        };
        let n = ready!(poll_io(
            tls.read(&mut PollIo { tcp, cx }, buf.initialize_unfilled())
        ))?;
        buf.advance(n);
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Socket {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let Self { tcp, session } = self.get_mut();
        match session {
            Some(tls) => poll_io(tls.write(&mut PollIo { tcp, cx }, buf)),
            None => Pin::new(tcp).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let Self { tcp, session } = self.get_mut();
        match session {
            Some(tls) => poll_io(tls.flush(&mut PollIo { tcp, cx })),
            None => Pin::new(tcp).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let Self { tcp, session } = self.get_mut();
        if let Some(tls) = session {
            ready!(poll_io(tls.shutdown(&mut PollIo { tcp, cx })))?;
        }
        Pin::new(tcp).poll_shutdown(cx)
    }
}
