use super::*;
use itinavis_files::{Kind, Publication};
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::TcpListener,
    path::Path,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

struct Request {
    first: String,
    headers: Vec<String>,
    body: Vec<u8>,
}
impl Request {
    fn contains(&self, s: &str) -> bool {
        self.headers
            .iter()
            .any(|entry| entry.eq_ignore_ascii_case(s))
    }
}
struct Reply {
    status: &'static str,
    headers: &'static str,
    body: String,
}
fn reply(status: &'static str, headers: &'static str, body: &str) -> Reply {
    Reply {
        status,
        headers,
        body: body.to_owned(),
    }
}
fn server(replies: Vec<Reply>) -> (String, Receiver<Request>) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/root/", socket.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for reply in replies {
            let (mut client, _) = socket.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&client);
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut headers = vec![];
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some(size) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
                    length = size.trim().parse().unwrap();
                }
                headers.push(line.trim().to_owned());
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let response = format!(
                "HTTP/1.1 {}\r\nConnection: close\r\n{}Content-Length: {}\r\n\r\n{}",
                reply.status,
                reply.headers,
                reply.body.len(),
                reply.body
            );
            tx.send(Request {
                first: first.trim().into(),
                headers,
                body,
            })
            .unwrap();
            client.write_all(response.as_bytes()).unwrap();
        }
    });
    (url, rx)
}

fn prop(path: &str, folder: bool) -> String {
    let ty = if folder { "<d:collection/>" } else { "" };
    format!(
        r#"<d:response><d:href>{path}</d:href><d:propstat><d:prop>
      <d:resourcetype>{ty}</d:resourcetype><d:getcontentlength>4</d:getcontentlength>
      <d:getlastmodified>Wed, 21 Oct 2015 07:28:00 GMT</d:getlastmodified>
      <d:getetag>&quot;v1&quot;</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"#
    )
}
fn listing(items: &str) -> Reply {
    reply(
        "207 Multi-Status",
        "",
        &format!(r#"<d:multistatus xmlns:d="DAV:">{items}</d:multistatus>"#),
    )
}

#[test]
fn rejects_escaped_segments_cleartext_and_embedded_secrets() {
    for root in [
        "http://example.test/",
        "https://u:pw@example.test/a",
        "https://example.test/r/%2f",
        "https://example.test/a/../b",
        "https://example.test/a/%2e%2e/b",
        "https://example.test/a//b",
        "https://example.test/a?signed=yes",
        "https://example.test/%xz",
    ] {
        assert!(connect(root, "", "", false).is_err(), "{root}");
    }
    let root = connect("http://[::1]:8080/путь/", "", "", true).unwrap();
    assert_eq!(root.source.publication(), Publication::ReadOnly);
    let path = root
        .source
        .resolve_uri("http://[::1]:8080/путь/a%20b")
        .unwrap();
    assert_eq!(path, Path::new("/a b"));
    assert!(
        root.source
            .resolve_uri("https://example.test/путь/a")
            .is_none()
    );
    assert!(root.source.resolve_uri("/путь2/x").is_none());
    assert!(root.source.create_dir(Path::new("/new")).is_err());
}

#[test]
fn propfind_requires_self_and_all_direct_children() {
    let parent = prop("/root/", true);
    let file = prop("/root/%D1%8F%20x", false);
    let forbidden = file.replace("200 OK", "403 Forbidden");
    let (url, rx) = server(vec![
        listing(&format!("{parent}{file}")),
        listing(&file),
        listing(&format!("{parent}{file}{file}")),
        listing(&format!("{parent}{forbidden}")),
        listing(&format!("{parent}{}", prop("/root/x/a", false))),
        listing(&format!(
            "{parent}{}",
            prop("https://elsewhere.test/root/b", false)
        )),
        reply(
            "207 Multi-Status",
            "",
            r#"<d:multistatus xmlns:d="DAV:"><d:response>"#,
        ),
    ]);
    let root = connect(&url, "user", "pass", false).unwrap();
    let entries = root.source.list(&root.path).unwrap();
    assert_eq!(entries.len(), 1);
    let request = rx.recv().unwrap();
    assert_eq!(request.first, "PROPFIND /root/ HTTP/1.1");
    assert!(request.contains("Depth: 1"));
    assert!(request.contains("Authorization: Basic dXNlcjpwYXNz"));
    assert_eq!(entries[0].path, Path::new("/я x"));
    assert_eq!(entries[0].size, Some(4));
    assert!(entries[0].metadata.modified.is_some());
    for _ in 0..6 {
        assert!(root.source.list(&root.path).is_err());
    }
}

#[test]
fn exact_http_resource_supports_head_and_range_but_no_listing_or_redirect() {
    let (url, rx) = server(vec![
        reply("200 OK", "ETag: \"test\"\r\n", "body"),
        reply(
            "206 Partial Content",
            "Content-Range: bytes 0-1/4\r\n",
            "bo",
        ),
        reply("200 OK", "", "body"),
        reply("302 Found", "Location: https://elsewhere.test/\r\n", ""),
    ]);
    let root = resource(&format!("{url}item"), "", "").unwrap();
    assert_eq!(
        root.source.list(Path::new("/")).unwrap_err().kind(),
        ErrorKind::Unsupported
    );
    let info = root.source.transfer_info(&root.path).unwrap().unwrap();
    assert_eq!(info.size, Some(4));
    assert_eq!(rx.recv().unwrap().first, "HEAD /root/item HTTP/1.1");
    let mut buffer = String::new();
    root.source
        .preview(&root.path, 2)
        .unwrap()
        .read_to_string(&mut buffer)
        .unwrap();
    assert_eq!(buffer, "bo");
    assert!(rx.recv().unwrap().contains("range: bytes=0-1"));
    buffer.clear();
    root.source
        .open(&root.path)
        .unwrap()
        .read_to_string(&mut buffer)
        .unwrap();
    assert_eq!(buffer, "body");
    assert!(root.source.open(&root.path).is_err());
}

#[test]
fn writes_are_conditional_and_deletes_never_expand_a_directory() {
    let info = prop("/root/file", false);
    let (url, rx) = server(vec![
        reply("201 Created", "", ""),
        listing(&info),
        listing(&info),
        reply("412 Precondition Failed", "", ""),
        listing(&info),
        reply("201 Created", "", ""),
        listing(&info),
        reply("204 No Content", "", ""),
    ]);
    let root = connect(&url, "", "", false).unwrap();
    let path = Path::new("/file");
    root.source.write_new(path, &mut &b"body"[..]).unwrap();
    let request = rx.recv().unwrap();
    assert_eq!(request.first, "PUT /root/file HTTP/1.1");
    assert_eq!(request.body, b"body");
    assert!(request.contains("If-None-Match: *"));
    let id = root.source.transfer_id(path).unwrap().unwrap();
    assert_eq!(
        root.source
            .publish(path, Some(id), &mut &b"new"[..])
            .unwrap_err()
            .kind(),
        ErrorKind::AlreadyExists
    );
    rx.recv().unwrap();
    rx.recv().unwrap();
    assert!(rx.recv().unwrap().contains("If-Match: \"v1\""));
    assert!(
        root.source
            .copy_new_checked(path, Path::new("/other"), Some(id))
            .unwrap()
    );
    rx.recv().unwrap();
    let copy = rx.recv().unwrap();
    assert!(copy.contains("Overwrite: F"));
    assert!(copy.contains(&format!("Destination: {url}other")));
    assert!(
        root.source
            .remove_checked(path, Kind::Folder, None)
            .is_err()
    );
    root.source
        .remove_checked(path, Kind::File, Some(id))
        .unwrap();
    rx.recv().unwrap();
    let del = rx.recv().unwrap();
    assert_eq!(del.first, "DELETE /root/file HTTP/1.1");
    assert!(del.contains("If-Match: \"v1\""));
}

#[test]
fn depth_zero_may_retry_only_one_exact_collection_slash() {
    let slash = "Location: /root/sub/\r\n";
    let target = Path::new("/sub");
    let (url, rx) = server(vec![
        reply("308 Permanent Redirect", slash, ""),
        listing(&prop("/root/sub/", true)),
        reply("301 Moved Permanently", "Location: /root/other/\r\n", ""),
        reply(
            "301 Moved Permanently",
            "Location: http://127.0.0.1:0/root/sub/\r\n",
            "",
        ),
        reply(
            "301 Moved Permanently",
            "Location: /root/sub/\r\nLocation: /root/other/\r\n",
            "",
        ),
        reply("301 Moved Permanently", slash, ""),
        reply("301 Moved Permanently", slash, ""),
        reply("301 Moved Permanently", slash, ""),
        listing(&prop("/root/sub/", false)),
    ]);
    let root = connect(&url, "user", "pass", false).unwrap();
    let info = root.source.transfer_info(target).unwrap().unwrap();
    assert_eq!(info.kind, Kind::Folder);
    for expected in ["/root/sub", "/root/sub/"] {
        let req = rx.recv().unwrap();
        assert_eq!(req.first, format!("PROPFIND {expected} HTTP/1.1"));
        assert!(req.contains("Depth: 0"));
    }
    for _ in 0..5 {
        assert!(root.source.transfer_info(target).is_err());
    }
    assert_eq!(rx.into_iter().count(), 7);
}
