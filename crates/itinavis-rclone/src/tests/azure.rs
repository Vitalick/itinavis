//! Exercise the real Azure Blob backend against an isolated loopback fixture.
//! The synthetic SAS URL is valid only inside this test.
use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn serve(mut stream: TcpStream) -> String {
    // On Windows an accepted socket inherits nonblocking mode from its listener.
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut request = BufReader::new(&stream);
    let mut line = String::new();
    request.read_line(&mut line).unwrap();
    let mut range = false;
    loop {
        let mut header = String::new();
        if request.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
            break;
        }
        range |= header.to_lowercase().contains("range: bytes=0-2");
    }
    let raw = line.split_ascii_whitespace().nth(1).unwrap();
    let path = raw.split('?').next().unwrap().replace("%2F", "/");
    let headers = "Last-Modified: Sun, 01 Jan 2023 00:00:00 GMT\r\nETag: \"tag\"\r\nx-ms-blob-type: BlockBlob\r\nx-ms-request-id: fixture\r\nx-ms-version: 2021-08-06\r\n";
    let list = r#"<?xml version="1.0" encoding="utf-8"?><EnumerationResults ServiceEndpoint="http://localhost/" ContainerName="container"><Prefix>folder/</Prefix><Blobs><Blob><Name>folder/report.txt</Name><Properties><Last-Modified>Sun, 01 Jan 2023 00:00:00 GMT</Last-Modified><Etag>"tag"</Etag><Content-Length>6</Content-Length><Content-Type>text/plain</Content-Type><BlobType>BlockBlob</BlobType><LeaseStatus>unlocked</LeaseStatus><LeaseState>available</LeaseState></Properties></Blob></Blobs><NextMarker /></EnumerationResults>"#;
    let (status, len, extra, body) = if line.starts_with("GET ") && raw.contains("comp=list") {
        (
            "200 OK",
            list.len(),
            "Content-Type: application/xml\r\n",
            list,
        )
    } else if path.ends_with("/folder/report.txt") && line.starts_with("HEAD ") {
        ("200 OK", 6, "Content-Type: text/plain\r\n", "")
    } else if path.ends_with("/folder/report.txt") && line.starts_with("GET ") {
        if range {
            (
                "206 Partial Content",
                3,
                "Content-Range: bytes 0-2/6\r\n",
                "abc",
            )
        } else {
            ("200 OK", 6, "Content-Type: text/plain\r\n", "abcdef")
        }
    } else {
        ("404 Not Found", 0, "x-ms-error-code: BlobNotFound\r\n", "")
    };
    write!(stream,"HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {len}\r\n{headers}{extra}\r\n{body}").unwrap();
    format!("{} {path}", line.split_ascii_whitespace().next().unwrap())
}

#[test]
fn azure_blob_uses_only_the_chosen_prefix_and_exports_exact_bytes() {
    let mut tool = match Program::locate() {
        Ok(p) => p,
        Err(e) if e.kind() == ErrorKind::NotFound => return,
        Err(e) => panic!("rclone not available: {e}"),
    };
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    let port = socket.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let finished = stop.clone();
    let server = std::thread::spawn(move || {
        let mut requests = vec![];
        while !finished.load(Ordering::Relaxed) {
            match socket.accept() {
                Ok((stream, _)) => requests.push(serve(stream)),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("loopback: {e}"),
            }
        }
        requests
    });
    let folder = tempfile::tempdir().unwrap();
    let config = folder.path().join("rclone.conf");
    fs::write(&config,format!("[reports]\ntype = azureblob\nsas_url = http://localhost:{port}/container?sp=rl&sv=2021-08-06&sr=c&sig=fixture\n")).unwrap();
    tool.config = Some(config);
    let location = mount("reports", "container/folder", tool);
    let source = &location.source;
    let run = || -> io::Result<()> {
        let entries = source.list(&location.path)?;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path.file_name().unwrap(), "report.txt");
        let mut body = String::new();
        source.open(&entries[0].path)?.read_to_string(&mut body)?;
        assert_eq!(body, "abcdef");
        let mut sample = String::new();
        source
            .preview(&entries[0].path, 3)?
            .read_to_string(&mut sample)?;
        assert_eq!(sample, "abc");
        assert!(source.remove(&entries[0].path, Kind::File).is_err());
        Ok(())
    };
    let result = run();
    stop.store(true, Ordering::Relaxed);
    let requests = server.join().unwrap();
    assert!(result.is_ok(), "{result:?} {requests:?}");
    assert!(
        requests
            .iter()
            .any(|r| r == "GET /container/folder/report.txt")
    );
    assert!(
        requests
            .iter()
            .all(|r| r.starts_with("GET /container") || r.starts_with("HEAD /container"))
    );
}
