use itinavis_terminal::{Emulation, Session};
use itinavis_terminal_local::transport::{Endpoint, LineEnding, Profile, Protocol, Terminal};
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

fn tcp(protocol: Protocol) -> (TcpListener, Profile) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = Endpoint::Tcp {
        protocol,
        host: "127.0.0.1".into(),
        port: listener.local_addr().unwrap().port(),
    };
    (
        listener,
        Profile {
            endpoint,
            emulation: Emulation::Vt100,
            line_ending: LineEnding::CrLf,
        },
    )
}

#[test]
#[ignore = "requires permission to connect to a loopback TCP socket"]
fn raw_tcp_keeps_bytes_and_releases_socket_on_drop() {
    let (listener, profile) = tcp(Protocol::Raw);
    let session = Terminal::open(profile).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    session.send(b"hi\xff\r".to_vec()).unwrap();
    let mut buffer = [0; 5];
    peer.read_exact(&mut buffer).unwrap();
    assert_eq!(&buffer, b"hi\xff\r\n");
    peer.write_all(b"ok").unwrap();
    let reader = session.output();
    let mut echo = Vec::new();
    for _ in 0..200 {
        if let Ok(bytes) = reader.try_recv() {
            echo.extend(bytes);
        }
        if echo.len() >= 2 {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(echo, b"ok");
    drop(session);
    assert_eq!(peer.read(&mut buffer).unwrap(), 0);
}

#[test]
#[ignore = "requires permission to connect to a loopback TCP socket"]
fn telnet_negotiates_type() {
    let (listener, profile) = tcp(Protocol::Telnet);
    let _session = Terminal::open(profile).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    peer.write_all(b"\xff\xfd\x18\xff\xfa\x18\x01\xff\xf0")
        .unwrap();
    let expected = b"\xff\xfb\x18\xff\xfa\x18\0vt100\xff\xf0";
    let mut bytes = [0; 14];
    peer.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, expected);
}

#[test]
#[ignore = "requires permission to connect to a loopback TCP socket"]
fn direct_tls_never_downgrades_on_plaintext() {
    let (listener, profile) = tcp(Protocol::TelnetTls);
    let task = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.write_all(b"plaintext\r\n").unwrap();
    });
    let Err(error) = Terminal::open(profile) else {
        panic!("unexpected TLS connection")
    };
    assert_ne!(error.kind(), std::io::ErrorKind::PermissionDenied);
    task.join().unwrap();
}
