use itinavis_files::{CopyProgress, Kind, LocalFiles, Location, Publication, copy_items};
use itinavis_s3_client::{Credentials, S3Profile};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[test]
fn profiles_never_serialize_keys_or_merge_different_prefixes() {
    let a = S3Profile {
        bucket: "demo".into(),
        prefix: "data".into(),
        anonymous: true,
        ..Default::default()
    };
    let raw = serde_json::to_string(&a).unwrap();
    assert!(serde_json::from_str::<S3Profile>(r#"{"secret":"not-in-a-profile"}"#).is_err());
    let mut b: S3Profile = serde_json::from_str(&raw).unwrap();
    b.prefix = "data/other/".into();
    let a = a.connect().unwrap();
    let b = b.connect().unwrap();
    assert!(a.same_storage(&b));
    assert_ne!(a.storage_path(), b.storage_path());
    assert_eq!(a.source.storage_path(Path::new("/other")), b.storage_path());
    assert_eq!(a.source.publication(), Publication::ReadOnly);
    assert!(
        a.source
            .write_new(Path::new("/file"), &mut &b"test"[..])
            .is_err()
    );
    assert!(a.source.resolve_uri("s3://demo/database/file").is_none());
    assert!(a.source.resolve_uri("s3://other/data/file").is_none());
    for name in [
        "s3://demo/data/a//b",
        "s3://demo/data/one/../two",
        "s3://demo/data/%20",
    ] {
        let path = a.source.resolve_uri(name).unwrap();
        assert_eq!(a.source.display_path(&path), name);
    }
}

fn mount(responses: Vec<String>) -> (Location, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let profile = S3Profile {
        bucket: "demo".into(),
        endpoint: format!("http://{}", listener.local_addr().unwrap()),
        prefix: "data".into(),
        path_style: true,
        ..Default::default()
    };
    let folder = profile
        .connect_with(Credentials::new("test", "dummy", None).unwrap())
        .unwrap();
    let handle = thread::spawn(move || {
        responses
            .into_iter()
            .map(|response| {
                let start = std::time::Instant::now();
                let mut socket = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(8) =>
                        {
                            thread::sleep(Duration::from_millis(5))
                        }
                        _ => panic!("Missing request"),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                let mut r = BufReader::new(&socket);
                let mut request = String::new();
                while !request.ends_with("\r\n\r\n") {
                    assert_ne!(r.read_line(&mut request).unwrap(), 0);
                }
                let mut bytes = vec![
                    0;
                    request
                        .lines()
                        .find_map(|s| s
                            .to_ascii_lowercase()
                            .strip_prefix("content-length: ")?
                            .parse::<usize>()
                            .ok())
                        .unwrap_or_default()
                ];
                r.read_exact(&mut bytes).unwrap();
                socket.write_all(response.as_bytes()).unwrap();
                request + &String::from_utf8(bytes).unwrap()
            })
            .collect()
    });
    (folder, handle)
}
fn response(status: u16, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} mock\r\nConnection: close\r\nContent-Length: {}\r\nETag: \"test\"\r\n\r\n{body}",
        body.len()
    )
}
fn listing(data: &str, more: bool) -> String {
    let next = if more {
        "<NextContinuationToken>next</NextContinuationToken>"
    } else {
        ""
    };
    response(
        200,
        &format!(
            "<ListBucketResult><IsTruncated>{more}</IsTruncated>{next}{data}</ListBucketResult>"
        ),
    )
}

#[test]
fn pages_flat_scan_and_bounded_preview() {
    let (folder, server) = mount(vec![
        listing(
            "<CommonPrefixes><Prefix>data/x/</Prefix></CommonPrefixes>",
            true,
        ),
        listing(
            "<Contents><Key>data/x</Key><Size>0</Size></Contents>",
            false,
        ),
        listing(
            "<Contents><Key>data/x</Key><Size>0</Size></Contents><Contents><Key>data/x/a</Key><Size>4</Size></Contents><Contents><Key>data/empty/</Key><Size>0</Size></Contents>",
            false,
        ),
        response(200, "abcd"),
        response(206, "ab").replace("ETag:", "Content-Range: bytes 0-1/4\r\nETag:"),
    ]);
    let list = folder.source.list(&folder.path).unwrap();
    assert_eq!(list.len(), 2);
    let prefix = &list.iter().find(|e| e.kind == Kind::Folder).unwrap().path;
    assert_ne!(
        prefix,
        &list.iter().find(|e| e.kind == Kind::File).unwrap().path
    );
    let tree = folder
        .source
        .flat_tree(&folder.path, &|| Ok(()))
        .unwrap()
        .unwrap();
    assert_eq!(tree.len(), 3);
    assert!(tree[&folder.path.join("empty")].is_empty());
    let a = &tree[prefix][0];
    assert_eq!(a.size, Some(4));
    let bytes = std::io::read_to_string(folder.source.preview(&a.path, 2).unwrap()).unwrap();
    assert_eq!(bytes, "ab");
    let requests = server.join().unwrap();
    assert!(requests[0].contains("delimiter="));
    assert!(requests[1].contains("continuation-token=next"));
    assert!(!requests[2].contains("delimiter="));
    assert!(requests[4].contains("data/x/a "));
    assert!(requests[4].to_lowercase().contains("range: bytes=0-1"));
}

#[test]
fn empty_intermediate_page_cannot_hide_a_folder_or_a_failed_listing() {
    let (folder, server) = mount(vec![
        response(404, ""),
        listing("", true),
        listing(
            "<Name>demo</Name><EncodingType>url</EncodingType><Prefix>data%2Fx%2F</Prefix><Delimiter>%2F</Delimiter><ContinuationToken>next</ContinuationToken><Contents><Key>data%2Fx%2Fy</Key><Size>3</Size></Contents>",
            false,
        ),
        response(404, ""),
        listing("", true),
        response(403, ""),
    ]);
    let path = folder.path.join("x");
    let entry = folder.source.transfer_info(&path).unwrap().unwrap();
    assert_eq!(entry.kind, Kind::Folder);
    assert_eq!(
        folder.source.transfer_info(&path).unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    let requests = server.join().unwrap();
    for i in [2, 5] {
        assert!(requests[i].contains("continuation-token=next"));
    }
}

#[test]
fn a_marker_and_an_empty_file_cannot_authorize_each_others_deletion() {
    let (folder, server) = mount(vec![
        response(200, ""),
        response(200, ""),
        listing(
            "<Contents><Key>data/x/</Key><Size>0</Size></Contents>",
            false,
        ),
        response(200, ""),
        response(200, ""),
    ]);
    let source = &folder.source;
    let file = folder.path.join("x");
    let marker = folder.path.join("x~p");
    let file_id = source.transfer_id(&file).unwrap();
    let marker_id = source.transfer_id(&marker).unwrap();
    assert_ne!(file_id, marker_id);
    for (path, kind, wrong_id) in [
        (&marker, Kind::Folder, file_id),
        (&file, Kind::File, marker_id),
    ] {
        assert_eq!(
            source
                .remove_checked(path, kind, wrong_id)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidData
        );
    }
    let requests = server.join().unwrap();
    assert!(requests[0].starts_with("HEAD /demo/data/x "));
    assert!(requests[1].starts_with("HEAD /demo/data/x/ "));
    assert!(requests.iter().all(|r| !r.starts_with("DELETE ")));
}

#[test]
fn a_flat_scan_rejects_conflicting_slash_keys_and_stale_empty_pages() {
    let first = listing(
        "<Contents><Key>data/x/</Key><Size>0</Size></Contents>",
        true,
    );
    let (folder, server) = mount(vec![
        first.clone(),
        listing(
            "<Contents><Key>data/x/</Key><Size>4</Size></Contents>",
            false,
        ),
        first,
        listing("<Prefix>data/other/</Prefix><KeyCount>0</KeyCount>", false),
    ]);
    for _ in 0..2 {
        assert_eq!(
            folder
                .source
                .flat_tree(&folder.path, &|| Ok(()))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidData
        );
    }
    assert_eq!(server.join().unwrap().len(), 4);
}

#[test]
fn uploads_go_straight_to_a_conditional_commit() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hello"), "hello world").unwrap();
    let src = Location {
        source: Arc::new(LocalFiles),
        path: dir.path().to_owned(),
    };
    let (folder, server) = mount(vec![
        response(404, ""),
        listing("", false),
        response(200, ""),
    ]);
    let progress = CopyProgress::default();
    copy_items(
        &src,
        src.source.list(&src.path).unwrap(),
        &folder,
        &progress,
    )
    .unwrap();
    let requests = server.join().unwrap();
    assert!(requests[2].starts_with("PUT /demo/data/hello "));
    assert!(requests[2].to_lowercase().contains("if-none-match: *"));
    assert!(requests[2].ends_with("hello world"));
    assert_eq!(progress.bytes().0, 11);
}

#[test]
fn a_new_source_version_with_the_same_etag_after_copy_cannot_be_deleted() {
    let source_head = |version: &str| {
        response(200, "").replace("ETag:", &format!("x-amz-version-id: {version}\r\nETag:"))
    };
    let (folder, server) = mount(vec![
        source_head("original"),
        source_head("original"),
        response(200, "").replace("ETag:", "x-amz-version-id: original\r\nETag:"),
        response(200, "<Tagging><TagSet/></Tagging>")
            .replace("ETag:", "x-amz-version-id: original\r\nETag:"),
        response(200, ""),
        source_head("replaced"),
    ]);
    let source = &folder.source;
    let file = folder.path.join("x");
    let id = source.transfer_id(&file).unwrap();
    assert!(
        source
            .copy_new_checked(&file, &folder.path.join("y"), id)
            .unwrap()
    );
    assert_eq!(
        source
            .remove_checked(&file, Kind::File, id)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidData
    );
    let requests = server.join().unwrap();
    assert!(requests[2].starts_with("HEAD /demo/data/x?versionId=original "));
    assert!(requests[4].starts_with("PUT /demo/data/y "));
    assert!(requests[4].contains("if-none-match: *"));
    assert!(requests[5].starts_with("HEAD /demo/data/x "));
}
