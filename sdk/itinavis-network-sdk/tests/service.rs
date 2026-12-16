//! Exercise the actual dynamically loaded service, including its host binding.
use http::{Request, StatusCode};
use itinavis_network_sdk::{Body, Client};
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Seek, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

fn request(socket: &mut BufReader<TcpStream>) -> (String, Vec<u8>) {
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        assert_ne!(socket.read_line(&mut head).unwrap(), 0);
    }
    let len = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .unwrap_or("0")
        .parse::<usize>()
        .unwrap();
    let mut body = vec![0; len];
    socket.read_exact(&mut body).unwrap();
    (head, body)
}

#[test]
fn shared_pool_preserves_headers_bytes_and_staged_uploads_without_following_redirects() {
    itinavis_network_tls::install();
    let client = Client::new(Duration::from_secs(5), 1).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    const FILE: &[u8] = &[0xfa; 128 * 1024];
    let server = thread::spawn(move || {
        // Both requests must arrive on this single connection.
        let (socket, _) = listener.accept().unwrap();
        drop(listener);
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut socket = BufReader::new(socket);
        let (head, bytes) = request(&mut socket);
        assert!(head.starts_with("PROPFIND /a//../%2Fx?q=a%2Bb HTTP/1.1\r\n"));
        assert!(head.contains("x-repeat: one\r\nx-repeat: two\r\n"));
        assert_eq!(bytes, b"\x00\xff");
        socket.get_mut().write_all(
            b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /must-not-follow\r\nContent-Length: 0\r\n\r\n"
        ).unwrap();
        let (head, bytes) = request(&mut socket);
        assert!(head.starts_with("PUT /target HTTP/1.1\r\n"));
        assert_eq!(bytes, FILE);
        socket.get_mut().write_all(
            b"HTTP/1.1 200 OK\r\nX-Repeat: one\r\nX-Repeat: \xff\r\nContent-Length: 4\r\n\r\n\x00\xff\x01\x80"
        ).unwrap();
    });

    let req = Request::builder()
        .method("PROPFIND")
        .uri(format!("{base}/a//../%2Fx?q=a%2Bb"))
        .header("content-length", 2)
        .header("x-repeat", "one")
        .header("x-repeat", "two")
        .body(Body::Bytes(b"\x00\xff"))
        .unwrap();
    let reply = client.request(req).unwrap();
    assert_eq!(reply.status(), StatusCode::TEMPORARY_REDIRECT);
    drop(reply);

    let mut file = tempfile::tempfile().unwrap();
    file.write_all(FILE).unwrap();
    file.rewind().unwrap();
    let req = Request::put(format!("{base}/target"))
        .header("content-length", FILE.len())
        .body(Body::Staged(file))
        .unwrap();
    let reply = client.request(req).unwrap();
    drop(client);
    assert_eq!(reply.status(), StatusCode::OK);
    let mut repeated = reply.headers().get_all("x-repeat").iter();
    assert_eq!(repeated.next().unwrap().as_bytes(), b"one");
    assert_eq!(repeated.next().unwrap().as_bytes(), b"\xff");
    let mut reader = reply.into_body();
    assert_eq!(reader.read(&mut []).unwrap(), 0);
    let mut first = [0; 1];
    reader.read_exact(&mut first).unwrap();
    assert_eq!(first, [0]);
    let mut rest = Vec::new();
    reader.read_to_end(&mut rest).unwrap();
    assert_eq!(rest, b"\xff\x01\x80");
    server.join().unwrap();
}

#[test]
fn read_timeout_does_not_disclose_the_signed_uri() {
    itinavis_network_tls::install();
    let client = Client::new(Duration::from_secs(1), 1).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/?token=do-not-log",
        listener.local_addr().unwrap()
    );
    let (release, wait) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut socket = BufReader::new(socket);
        request(&mut socket);
        socket
            .get_mut()
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n")
            .unwrap();
        let _ = wait.recv_timeout(Duration::from_secs(5));
    });
    let req = Request::get(url).body(Body::Bytes(b"")).unwrap();
    let mut reader = client.request(req).unwrap().into_body();
    let error = reader.read(&mut [0]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert!(!error.to_string().contains("do-not-log"));
    drop(reader);
    release.send(()).unwrap();
    server.join().unwrap();
}

#[test]
fn timed_out_upload_is_released_once_by_the_originating_module() {
    use std::sync::mpsc::{self, RecvTimeoutError};

    struct Part(Vec<u8>, mpsc::Sender<()>);

    impl AsRef<[u8]> for Part {
        fn as_ref(&self) -> &[u8] {
            &self.0
        }
    }

    impl Drop for Part {
        fn drop(&mut self) {
            let _ = self.1.send(());
        }
    }

    itinavis_network_tls::install();
    let client = Client::new(Duration::from_secs(1), 1).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/part", listener.local_addr().unwrap());
    let (release, wait) = mpsc::channel();
    let server = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        // Hold the connection open without draining the multipart upload.
        let _ = wait.recv_timeout(Duration::from_secs(5));
        drop(socket);
    });
    let (freed, notices) = mpsc::channel();
    let req = Request::put(url)
        .body(Body::owned(Part(vec![0xaa; 8 * 1024 * 1024], freed)))
        .unwrap();
    let error = client.request(req).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    drop(client);
    release.send(()).unwrap();
    server.join().unwrap();
    notices.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        notices.recv_timeout(Duration::from_secs(1)),
        Err(RecvTimeoutError::Disconnected)
    );
}
