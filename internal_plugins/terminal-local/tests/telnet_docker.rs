//! Public-API checks against the GNU Telnet daemon in testing/docker/Test-Telnet.ps1.
use itinavis_terminal::{Emulation, Session};
use itinavis_terminal_local::transport::{Endpoint, LineEnding, Profile, Protocol, Terminal};
use std::time::Duration;
use tokio_rustls::rustls::{CertificateError, Error as TlsError};

fn profile(port: &str, protocol: Protocol) -> Profile {
    Profile {
        endpoint: Endpoint::Tcp {
            host: "127.0.0.1".into(),
            port: std::env::var(port).unwrap().parse().unwrap(),
            protocol,
        },
        emulation: Emulation::Vt220,
        line_ending: LineEnding::CrLf,
    }
}

fn receive(session: &Terminal, marker: &[u8]) -> Vec<u8> {
    let output = session.output();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let mut bytes = Vec::new();
    let matched = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), async {
            while let Ok(chunk) = output.recv().await {
                bytes.extend(chunk);
                assert!(bytes.len() < 4096, "unexpected volume of server output");
                if bytes.windows(marker.len()).any(|w| w == marker) {
                    return true;
                }
            }
            false
        })
        .await
    });
    assert!(
        matches!(matched, Ok(true)),
        "Missing {:?}, received {:?}, transport error {:?}",
        String::from_utf8_lossy(marker),
        String::from_utf8_lossy(&bytes),
        session.error()
    );
    bytes
}

fn exchange(protocol: Protocol, port: &str) {
    let session = Terminal::open(profile(port, protocol)).unwrap();
    assert_eq!(session.emulation(), Emulation::Vt220);
    receive(&session, b"READY vt220");
    // A width of 255 forces the NAWS subnegotiation to quote an IAC byte.
    session.resize(255, 73).unwrap();
    session.send(b"A\xffB\r".to_vec()).unwrap();
    let answer = receive(&session, b" DONE");
    let expected = b"SIZE 255x73 BYTES A\xffB DONE";
    assert!(
        answer.windows(expected.len()).any(|w| w == expected),
        "{answer:?}"
    );
    session.send(b"Q".to_vec()).unwrap();
    receive(&session, b"BYE");
    eprintln!("{protocol:?} negotiated VT220, 255x73 and a literal IAC in both directions");
}

#[test]
#[ignore = "Requires testing/docker/Test-Telnet.ps1"]
fn plaintext_telnet() {
    exchange(Protocol::Telnet, "ITINAVIS_TEST_TELNET");
}

#[test]
#[ignore = "Requires testing/docker/Test-Telnet.ps1"]
fn direct_tls_telnet() {
    exchange(Protocol::TelnetTls, "ITINAVIS_TEST_TELNET_TLS");
}

#[test]
#[ignore = "Requires testing/docker/Test-Telnet.ps1"]
fn tls_rejects_correctly_signed_certificate_for_another_host() {
    let Err(error) = Terminal::open(profile(
        "ITINAVIS_TEST_TELNET_MISMATCH",
        Protocol::TelnetTls,
    )) else {
        panic!("TLS accepted a certificate issued for a different host");
    };
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
    assert!(
        matches!(
            error.get_ref().and_then(|e| e.downcast_ref::<TlsError>()),
            Some(TlsError::InvalidCertificate(
                CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. }
            ))
        ),
        "{error}"
    );
}
