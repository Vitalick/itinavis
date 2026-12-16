use itinavis_s3::{Client, Config, Credentials, Object};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::TcpListener;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

struct Recorded {
    line: String,
    headers: String,
    body: Vec<u8>,
}

fn reply(status: u16, headers: &str, text: &str) -> String {
    format!(
        "HTTP/1.1 {status} mock\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n{text}",
        text.len()
    )
}

fn xml(text: &str) -> String {
    reply(200, "Content-Type: application/xml\r\n", text)
}

fn service(responses: Vec<String>) -> (Client, JoinHandle<Vec<Recorded>>) {
    let (config, server) = listen(responses);
    let client = Client::new(
        config,
        Credentials::new("test", "dummy", Some("test-token")).unwrap(),
    )
    .unwrap();
    (client, server)
}

fn listen(responses: Vec<String>) -> (Config, JoinHandle<Vec<Recorded>>) {
    itinavis_network_tls::install();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let config = Config {
        endpoint: format!("http://{}", listener.local_addr().unwrap()),
        bucket: "bucket".into(),
        path_style: true,
        timeout: Duration::from_secs(5),
        ..Default::default()
    };
    let server = thread::spawn(move || {
        responses
            .into_iter()
            .map(|response| {
                let start = Instant::now();
                let mut stream = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(error)
                            if error.kind() == ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(8) =>
                        {
                            thread::sleep(Duration::from_millis(2))
                        }
                        Err(error) => {
                            panic!("Local S3 test server failed to accept a request: {error}")
                        }
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut socket = BufReader::new(&stream);
                let mut line = String::new();
                socket.read_line(&mut line).unwrap();
                let mut headers = String::new();
                let mut length = 0;
                loop {
                    let mut h = String::new();
                    assert_ne!(socket.read_line(&mut h).unwrap(), 0);
                    if h == "\r\n" {
                        break;
                    }
                    if let Some(size) = h.to_lowercase().strip_prefix("content-length: ") {
                        length = size.trim().parse().unwrap();
                    }
                    headers.push_str(&h);
                }
                let mut body = vec![0; length];
                socket.read_exact(&mut body).unwrap();
                stream.write_all(response.as_bytes()).unwrap();
                Recorded {
                    line,
                    headers,
                    body,
                }
            })
            .collect()
    });
    (config, server)
}

#[test]
fn list_buckets_is_explicit_account_scoped_and_paginated() {
    let page = xml(
        r#"<ListAllMyBucketsResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Buckets><Bucket><Name>assets</Name><BucketRegion>eu-west-1</BucketRegion></Bucket></Buckets><ContinuationToken>v+/</ContinuationToken></ListAllMyBucketsResult>"#,
    );
    let (mut config, server) = listen(vec![
        page.clone(),
        page,
        xml("<ListAllMyBucketsResult><Buckets/></ListAllMyBucketsResult>"),
        reply(403, "", ""),
    ]);
    config.bucket.clear();
    assert!(itinavis_s3::BucketBrowser::new(config.clone(), Credentials::anonymous()).is_err());
    let api =
        itinavis_s3::BucketBrowser::new(config, Credentials::new("test", "dummy", None).unwrap())
            .unwrap();
    let first = api.list(None).unwrap();
    assert_eq!(first.entries[0].name, "assets");
    assert_eq!(first.entries[0].region.as_deref(), Some("eu-west-1"));
    assert!(api.list(first.next.as_deref()).is_err());
    let empty = api.list(Some("end")).unwrap();
    assert!(empty.entries.is_empty() && empty.next.is_none());
    assert!(matches!(api.list(None),Err(e) if e.kind()==ErrorKind::PermissionDenied));
    let requests = server.join().unwrap();
    assert!(requests[0].line.starts_with("GET /?max-buckets=200 "));
    assert!(requests[1].line.contains("continuation-token=v%2B%2F"));
}

#[test]
fn versions_are_exact_paginated_and_bound_to_both_tag_and_id() {
    let (client, handle) = service(vec![
        xml(r#"<ListVersionsResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Name>bucket</Name><Prefix>a%25</Prefix><EncodingType>url</EncodingType><IsTruncated>true</IsTruncated><NextKeyMarker>a%25</NextKeyMarker><NextVersionIdMarker>deleted+</NextVersionIdMarker><Version><Key>a%25</Key><Size>1</Size><IsLatest>true</IsLatest><VersionId>now</VersionId><ETag>"one"</ETag></Version><DeleteMarker><Key>a%25</Key><IsLatest>false</IsLatest><VersionId>deleted+</VersionId></DeleteMarker></ListVersionsResult>"#),
        xml(r#"<ListVersionsResult><IsTruncated>false</IsTruncated><Version><Key>a%</Key><Size>3</Size><IsLatest>false</IsLatest><VersionId>v+/</VersionId><ETag>"old"</ETag></Version><Version><Key>a%other</Key><Size>3</Size><IsLatest>true</IsLatest><VersionId>other</VersionId><ETag>"unrelated"</ETag></Version></ListVersionsResult>"#),
        reply(206,"Content-Range: bytes 0-1/3\r\nx-amz-version-id: v+/\r\nETag: \"old\"\r\n","ab"),
        reply(200,"x-amz-version-id: now\r\nETag: \"one\"\r\n","x"),
        xml("<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>"),
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 1\r\nETag: \"one\"\r\nx-amz-version-id: now\r\n\r\n".into(),
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 3\r\nETag: \"old\"\r\nx-amz-version-id: v+/\r\n\r\n".into(),
        reply(200,"x-amz-version-id: v+/\r\n","<Tagging><TagSet><Tag><Key>a b</Key><Value>c+d</Value></Tag></TagSet></Tagging>"),
        xml("<InitiateMultipartUploadResult><UploadId>upload</UploadId></InitiateMultipartUploadResult>"),
        xml(r#"<CopyPartResult><ETag>"part"</ETag></CopyPartResult>"#),
        reply(200,"x-amz-version-id: restored\r\n",r#"<CompleteMultipartUploadResult><ETag>"new"</ETag></CompleteMultipartUploadResult>"#),
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 3\r\nETag: \"old\"\r\nx-amz-version-id: v+/\r\nx-amz-meta-note: approved\r\nx-amz-checksum-sha256: checksum\r\nx-amz-request-id: private\r\n\r\n".into(),
        reply(200,"x-amz-version-id: v+/\r\n","<Tagging><TagSet><Tag><Key>a</Key><Value>b</Value></Tag></TagSet></Tagging>"),
        reply(200,"x-amz-version-id: now\r\n","<Tagging><TagSet/></Tagging>"),
    ]);
    let first = client.versions("a%", None).unwrap();
    assert_eq!(first.entries.len(), 2);
    assert!(first.entries[0].latest);
    assert!(first.entries[1].deleted);
    let next = client.versions("a%", first.next.as_deref()).unwrap();
    assert_eq!(next.entries.len(), 1);
    let old = &next.entries[0].object;
    let now = &first.entries[0].object;
    let mut bytes = Vec::new();
    client
        .open_version(old, Some(2))
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes, b"ab");
    assert!(client.open_version(old, None).is_err());
    let restored = client.restore_version(old, now).unwrap();
    assert_eq!(restored.version_id.as_deref(), Some("restored"));
    let props = client.version_properties(old).unwrap();
    assert_eq!(
        props,
        vec![
            ("x-amz-checksum-sha256".into(), "checksum".into()),
            ("x-amz-meta-note".into(), "approved".into())
        ]
    );
    assert_eq!(
        client.version_tags(old).unwrap(),
        vec![("a".into(), "b".into())]
    );
    assert!(client.version_tags(old).is_err());
    let requests = handle.join().unwrap();
    assert!(
        requests[1]
            .line
            .contains("key-marker=a%25&version-id-marker=deleted%2B")
    );
    assert!(requests[2].line.contains("versionId=v%2B%2F"));
    assert!(requests[8].headers.contains("x-amz-tagging: a%20b=c%2Bd"));
    assert!(requests[10].headers.contains("if-match: \"one\""));
    assert!(
        requests[11]
            .headers
            .contains("x-amz-checksum-mode: ENABLED")
    );
    assert!(requests[12].line.contains("tagging=&versionId=v%2B%2F"));
    assert!(
        requests[9]
            .headers
            .contains("x-amz-copy-source: bucket/a%25?versionId=v%2B%2F")
    );
    assert!(requests.iter().all(|r| !r.line.starts_with("DELETE ")));
}

#[test]
fn stale_version_or_suspended_bucket_refuses_restore_without_copying() {
    let (client,handle) = service(vec![
        xml("<VersioningConfiguration><Status>Suspended</Status></VersioningConfiguration>"),
        xml("<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>"),
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 1\r\nETag: \"one\"\r\nx-amz-version-id: different\r\n\r\n".into(),
    ]);
    let now = Object {
        key: "a".into(),
        size: 1,
        etag: "\"one\"".into(),
        version_id: Some("current".into()),
        ..Default::default()
    };
    let old = Object {
        version_id: Some("old".into()),
        ..now.clone()
    };
    assert_eq!(
        client.restore_version(&old, &now).unwrap_err().kind(),
        ErrorKind::Unsupported
    );
    assert_eq!(
        client.restore_version(&old, &now).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert!(
        handle
            .join()
            .unwrap()
            .iter()
            .all(|r| !r.line.starts_with("PUT "))
    );
}

#[test]
fn signed_two_page_listing_and_exact_keys() {
    let (client, handle) = service(vec![
        xml(
            r#"<?xml version="1.0"?><ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><EncodingType>url</EncodingType><IsTruncated>true</IsTruncated><NextContinuationToken>opaque+/=</NextContinuationToken><Contents><Key>dir%2F%E2%98%83%20%2B%25</Key><Size>3</Size><ETag>&quot;id&quot;</ETag><LastModified>2020-01-01T00:00:00.000Z</LastModified><StorageClass>STANDARD</StorageClass></Contents><CommonPrefixes><Prefix>dir%2Fx%2F</Prefix></CommonPrefixes></ListBucketResult>"#,
        ),
        xml(
            "<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>dir/x</Key><Size>0</Size></Contents></ListBucketResult>",
        ),
        reply(200, "ETag: \"id\"\r\n", "abc"),
    ]);
    let first = client.list("dir/", false, None).unwrap();
    assert_eq!(first.objects[0].key, "dir/☃ +%");
    assert_eq!(first.objects[0].etag, "\"id\"");
    assert!(first.objects[0].modified.is_some());
    assert_eq!(first.prefixes, ["dir/x/"]);
    let second = client.list("dir/", false, first.next.as_deref()).unwrap();
    assert_eq!(second.objects[0].key, "dir/x");
    assert_eq!(second.next, None);
    let mut body = client.open_if_match("dir//./../%\\☃ +", "\"id\"").unwrap();
    let mut out = String::new();
    body.read_to_string(&mut out).unwrap();
    assert_eq!(out, "abc");
    let requests = handle.join().unwrap();
    assert!(requests[0].line.starts_with("GET /bucket/?list-type=2"));
    assert!(requests[0].line.contains("prefix=dir%2F&delimiter=%2F"));
    assert!(
        requests[0]
            .headers
            .contains("authorization: AWS4-HMAC-SHA256")
    );
    assert!(
        requests[0]
            .headers
            .contains("x-amz-security-token: test-token")
    );
    assert!(
        requests[1]
            .line
            .contains("continuation-token=opaque%2B%2F%3D")
    );
    assert_eq!(
        requests[2].line,
        "GET /bucket/dir//./../%25%5C%E2%98%83%20%2B HTTP/1.1\r\n"
    );
    assert!(requests[2].headers.contains("if-match: \"id\""));
}

#[test]
fn malformed_or_out_of_scope_pages_never_count_as_empty() {
    let failures = [
        "<Error><Code>Forbidden</Code></Error>",
        "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult><Error/>",
        "<ListBucketResult><IsTruncated>false</IsTruncated>",
        "<ListBucketResult><IsTruncated>true</IsTruncated></ListBucketResult>",
        "<ListBucketResult><IsTruncated>true</IsTruncated><NextContinuationToken>same</NextContinuationToken></ListBucketResult>",
        "<ListBucketResult><IsTruncated>false</IsTruncated><Contents><Key>other/x</Key><Size>0</Size></Contents></ListBucketResult>",
        "<ListBucketResult><IsTruncated>false</IsTruncated><EncodingType>url</EncodingType><Contents><Key>a%2F%FF</Key><Size>0</Size></Contents></ListBucketResult>",
    ];
    let (client, handle) = service(failures.iter().map(|s| xml(s)).collect());
    for failure in failures {
        assert!(client.list("a/", true, Some("same")).is_err(), "{failure}");
    }
    for request in handle.join().unwrap() {
        assert!(!request.line.contains("delimiter"))
    }
}

#[test]
fn no_silent_fallback_for_ignored_or_invalid_ranges() {
    let (client, handle) = service(vec![
        reply(206, "Content-Range: bytes 1-2/3\r\n", "bc"),
        reply(206, "Content-Range: bytes 0-1/3\r\n", "ab"),
        reply(200, "", "abc"),
        reply(403, "", "<Error><Message>private content</Message></Error>"),
        reply(307, "Location: http://127.0.0.1:1\r\n", ""),
    ]);
    let mut text = String::new();
    client
        .range("x", 1, 16)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "bc");
    assert!(client.range("x", 1, 16).is_err());
    assert!(client.range("x", 1, 16).is_err());
    let error = client.open("x").err().unwrap();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    assert!(!error.to_string().contains("private"));
    assert!(client.open("x").is_err());
    assert!(
        handle.join().unwrap()[0]
            .headers
            .contains("range: bytes=1-16")
    );
}

#[test]
fn conditional_operations_only_publish_confirmed_results() {
    let head = || {
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 3\r\nETag: \"one\"\r\nx-amz-version-id: v1\r\nx-amz-meta-kind: sample\r\n\r\n".to_string()
    };
    let tags = || {
        reply(
            200,
            "x-amz-version-id: v1\r\n",
            "<Tagging><TagSet/></Tagging>",
        )
    };
    let (client, handle) = service(vec![
        reply(200, "ETag: \"one\"\r\nx-amz-version-id: v1\r\n", ""),
        reply(412, "", ""),
        reply(200, "ETag: \"two\"\r\n", ""),
        head(),
        tags(),
        xml(
            "<InitiateMultipartUploadResult><UploadId>upload</UploadId></InitiateMultipartUploadResult>",
        ),
        xml("<CopyPartResult><ETag>\"part\"</ETag></CopyPartResult>"),
        xml("<CompleteMultipartUploadResult><ETag>\"copy\"</ETag></CompleteMultipartUploadResult>"),
        head(),
        tags(),
        xml(
            "<InitiateMultipartUploadResult><UploadId>failed</UploadId></InitiateMultipartUploadResult>",
        ),
        xml("<Error><Code>InternalError</Code></Error>"),
        reply(204, "", ""),
        reply(200, "ETag: \"two\"\r\n", ""),
        reply(204, "", ""),
        reply(200, "ETag: \"two\"\r\n", ""),
        reply(202, "", ""),
    ]);
    let obj = client.write_new("a +", &mut &b"123"[..]).unwrap();
    assert_eq!(obj.etag, "\"one\"");
    assert_eq!(obj.version_id.as_deref(), Some("v1"));
    assert_eq!(
        client
            .write_new("a +", &mut io::empty())
            .unwrap_err()
            .kind(),
        ErrorKind::AlreadyExists
    );
    let next = client.replace("a +", &obj.etag, &mut io::empty()).unwrap();
    assert_eq!(next.etag, "\"two\"");
    assert_eq!(client.copy_new(&obj, "b").unwrap().etag, "\"copy\"");
    assert!(client.copy_new(&obj, "c").is_err());
    client.delete("a +", &next.etag).unwrap();
    assert!(client.delete("a +", &next.etag).is_err());
    let r = handle.join().unwrap();
    assert_eq!(&r[0].body, b"123");
    assert!(r[0].headers.contains("if-none-match: *"));
    assert!(r[2].headers.contains("if-match: \"one\""));
    assert!(
        r[6].headers
            .contains("x-amz-copy-source: bucket/a%20%2B?versionId=v1")
    );
    assert!(r[5].headers.contains("x-amz-meta-kind: sample"));
    assert!(r[6].headers.contains("x-amz-copy-source-if-match: \"one\""));
    assert!(r[7].headers.contains("if-none-match: *"));
    assert!(r[12].line.starts_with("DELETE /bucket/c?uploadId=failed "));
    assert!(r[14].line.starts_with("DELETE /bucket/a%20%2B "));
    assert!(r[14].headers.contains("if-match: \"two\""));
}

#[test]
fn multipart_errors_only_abort_the_affected_upload() {
    let (client, handle) = service(vec![
        xml(
            "<InitiateMultipartUploadResult><UploadId>up+/</UploadId></InitiateMultipartUploadResult>",
        ),
        reply(200, "ETag: \"first\"\r\n", ""),
        reply(200, "ETag: \"second\"\r\n", ""),
        xml(" \n<Error><Code>InternalError</Code></Error>"),
        reply(204, "", ""),
    ]);
    let payload: u64 = 8 * 1024 * 1024;
    let mut input = io::repeat(7).take(payload).chain(&b"tail"[..]);
    assert!(client.write_new("new", &mut input).is_err());
    let r = handle.join().unwrap();
    assert_eq!(r[1].body.len() as u64, payload);
    assert_eq!(r[2].body, b"tail");
    assert!(r[3].headers.contains("if-none-match: *"));
    assert!(String::from_utf8_lossy(&r[3].body).contains("PartNumber>2<"));
    assert!(
        r[4].line
            .starts_with("DELETE /bucket/new?uploadId=up%2B%2F ")
    );
}

#[test]
fn unsupported_destinations_and_anonymous_writes_fail_before_io() {
    itinavis_network_tls::install();
    for endpoint in [
        "http://example.test",
        "https://u:p@host",
        "https://host/dir",
        "https://host?key=value",
        "https://host#frag",
    ] {
        let config = Config {
            endpoint: endpoint.into(),
            bucket: "bucket".into(),
            ..Default::default()
        };
        assert!(Client::new(config, Credentials::anonymous()).is_err());
    }
    let anon = Client::new(
        Config {
            bucket: "bucket".into(),
            ..Default::default()
        },
        Credentials::anonymous(),
    )
    .unwrap();
    assert_eq!(
        anon.write_new("x", &mut io::empty()).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    let (client, handle) = service(vec![]);
    assert!(client.delete("x", "*").is_err());
    assert!(client.copy_new(&Object::default(), "empty").is_err());
    handle.join().unwrap();
}

#[test]
fn an_empty_final_page_must_match_the_requested_scope() {
    let wrong = [
        "<Name>different</Name>",
        "<Prefix>b/</Prefix><KeyCount>0</KeyCount>",
        "<Delimiter>/</Delimiter>",
        "<ContinuationToken>stale</ContinuationToken>",
        "<StartAfter>a/z</StartAfter>",
        "<KeyCount>1</KeyCount>",
    ];
    let (client, handle) = service(
        wrong
            .iter()
            .map(|field| {
                xml(&format!(
                    "<ListBucketResult>{field}<IsTruncated>false</IsTruncated></ListBucketResult>"
                ))
            })
            .collect(),
    );
    for field in wrong {
        assert_eq!(
            client.list("a/", true, Some("next")).unwrap_err().kind(),
            ErrorKind::InvalidData,
            "{field}"
        );
    }
    assert_eq!(handle.join().unwrap().len(), wrong.len());
}
