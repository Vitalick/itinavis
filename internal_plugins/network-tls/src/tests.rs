use super::*;
use itinavis_tls_sdk::{Config, Session as Client};
use rustls::{
    ServerConfig, ServerConnection,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
};

// Throwaway self-signed P-256 identity for the in-memory server, with SAN
// itinavis.test. The private key and this test trust root never ship in the host.
const CERT: &[u8] = include_bytes!("../tests/fixtures/server.der");
const KEY: &[u8] = include_bytes!("../tests/fixtures/test-key.der");

/// # Safety
/// The caller must pass the error slot from `abi::call`.
unsafe extern "C" fn fixture_config(err: *mut Failure) -> Handle {
    let create = || {
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from(CERT))
            .map_err(io::Error::other)?;
        Ok(Box::into_raw(Box::new(client_config(roots)?)).cast())
    };
    // SAFETY: this test substitutes just the trust store, preserving the ABI.
    unsafe { guarded(err, create) }
}

extern "C" fn fixture_provider() -> *const std::ffi::c_void {
    static API: Api = Api {
        config: fixture_config,
        drop_config,
        session,
        drop_session,
        exchange,
    };
    std::ptr::from_ref(&API).cast()
}

fn config() -> Config {
    // SAFETY: the fixture provider has the production v1 ABI and static table.
    unsafe { itinavis_plugins::register_builtin(c"itinavis_tls_v1", fixture_provider) };
    Config::new().unwrap()
}

/// Read and write limits can stop the transport partway through any TLS record.
struct Peer {
    server: ServerConnection,
    readable: usize,
    writable: usize,
    closed: bool,
}

impl Peer {
    fn new() -> Self {
        let config =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![CertificateDer::from(CERT)],
                    PrivatePkcs8KeyDer::from(KEY).into(),
                )
                .unwrap();
        Self {
            server: ServerConnection::new(Arc::new(config)).unwrap(),
            readable: usize::MAX,
            writable: usize::MAX,
            closed: false,
        }
    }
}

impl Read for Peer {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.readable == 0 || !self.server.wants_write() {
            return Err(ErrorKind::WouldBlock.into());
        }
        let len = self.readable.min(buf.len());
        let n = self.server.write_tls(&mut &mut buf[..len])?;
        self.readable -= n;
        Ok(n)
    }
}

impl Write for Peer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.writable == 0 {
            return Err(ErrorKind::WouldBlock.into());
        }
        let len = self.writable.min(buf.len());
        let n = self.server.read_tls(&mut &buf[..len])?;
        self.writable -= n;
        let state = self
            .server
            .process_new_packets()
            .map_err(io::Error::other)?;
        self.closed = state.peer_has_closed();
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn blocked<T: std::fmt::Debug>(result: io::Result<T>) {
    assert_eq!(result.unwrap_err().kind(), ErrorKind::WouldBlock);
}

#[test]
fn nonblocking_handshake_data_and_close_across_the_sdk_boundary() {
    fn shared<T: Send + Sync + Clone>() {}
    fn movable<T: Send>() {}
    shared::<Config>();
    movable::<Client>();

    let mut client = config().clone().session("itinavis.test").unwrap();
    let mut peer = Peer::new();
    peer.writable = 3;
    blocked(client.handshake(&mut peer));
    peer.writable = usize::MAX;
    peer.readable = 17;
    blocked(client.handshake(&mut peer));
    peer.readable = usize::MAX;
    client.handshake(&mut peer).unwrap();
    assert!(!peer.server.is_handshaking());

    let mut bytes = [0; 5];
    blocked(client.read(&mut peer, &mut bytes));
    peer.writable = 5;
    assert_eq!(client.write(&mut peer, b"hello").unwrap(), 5);
    blocked(client.flush(&mut peer));
    blocked(client.write(&mut peer, b"retry"));
    peer.writable = usize::MAX;
    client.flush(&mut peer).unwrap();
    peer.server.reader().read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, b"hello");
    blocked(peer.server.reader().read(&mut bytes));

    peer.server.writer().write_all(b"world").unwrap();
    peer.readable = 2;
    blocked(client.read(&mut peer, &mut bytes));
    peer.readable = usize::MAX;
    assert_eq!(client.read(&mut peer, &mut bytes).unwrap(), 5);
    assert_eq!(&bytes, b"world");

    peer.writable = 2;
    blocked(client.shutdown(&mut peer));
    peer.writable = usize::MAX;
    client.shutdown(&mut peer).unwrap();
    assert!(peer.closed);
    let remaining = peer.writable;
    client.shutdown(&mut peer).unwrap();
    assert_eq!(peer.writable, remaining);
    assert_eq!(
        client.write(&mut peer, b"x").unwrap_err().kind(),
        ErrorKind::BrokenPipe
    );
    peer.server.send_close_notify();
    assert_eq!(client.read(&mut peer, &mut bytes).unwrap(), 0);
}

#[test]
fn empty_store_invalid_host_and_hostname_mismatch_fail_closed() {
    assert_eq!(
        client_config(RootCertStore::empty()).unwrap_err().kind(),
        ErrorKind::NotFound
    );
    let config = config();
    assert!(
        matches!(config.session("not a hostname"), Err(e) if e.kind() == ErrorKind::InvalidInput)
    );
    let mut client = config.session("different.test").unwrap();
    let err = client.handshake(&mut Peer::new()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert!(err.to_string().contains("certificate"), "{err}");
}

#[test]
fn transport_errors_are_not_reported_as_successful_handshakes() {
    struct Faulty(io::Result<usize>);
    impl Write for Faulty {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            std::mem::replace(&mut self.0, Err(ErrorKind::Other.into()))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Read for Faulty {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
    }
    for (response, expected) in [
        (Ok(0), ErrorKind::WriteZero),
        (Ok(usize::MAX), ErrorKind::InvalidData),
        (Err(ErrorKind::TimedOut.into()), ErrorKind::TimedOut),
    ] {
        let mut client = config().session("itinavis.test").unwrap();
        assert_eq!(
            client.handshake(&mut Faulty(response)).unwrap_err().kind(),
            expected
        );
    }
}
