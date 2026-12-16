//! Live S3 contract tests. Only the disposable loopback fixture in
//! testing/docker/Test-MinIO.ps1 supplies these variables.
use itinavis_files::Kind;
use itinavis_s3::{BucketBrowser, Client, Config, Credentials};
use itinavis_s3_client::S3Profile;
use std::io::{self, ErrorKind, Read};

fn setup() -> (Config, Credentials, Client) {
    // This fixture also exercises the S3 engine directly, outside the CLI.
    itinavis_network_tls::install();
    let port: u16 = std::env::var("ITINAVIS_MINIO_TEST_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let bucket = std::env::var("ITINAVIS_MINIO_TEST_BUCKET").unwrap();
    assert!(bucket.starts_with("itinavis-test-") && port > 0);
    let config = Config {
        endpoint: format!("http://127.0.0.1:{port}"),
        path_style: true,
        bucket,
        ..Config::default()
    };
    let auth = Credentials::from_env().unwrap();
    let client = Client::new(config.clone(), auth.clone()).unwrap();
    (config, auth, client)
}

fn read(mut body: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    body.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[test]
#[ignore = "run testing/docker/Test-MinIO.ps1"]
fn restricted_credentials_can_read_only_the_granted_prefix() -> io::Result<()> {
    let (config, _, _) = setup();
    let auth = Credentials::new(
        &std::env::var("ITINAVIS_LIMITED_KEY").unwrap(),
        &std::env::var("ITINAVIS_LIMITED_SECRET").unwrap(),
        None,
    )?;
    let limited = Client::new(config.clone(), auth.clone())?;
    let list = limited.list("allowed/", false, None)?;
    assert_eq!(list.objects.len(), 1);
    assert_eq!(read(limited.open("allowed/example.txt")?)?, b"allowed");
    assert_eq!(
        limited.list("denied/", false, None).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    assert_eq!(
        limited.open("denied/example.txt").err().unwrap().kind(),
        ErrorKind::PermissionDenied
    );
    assert_eq!(
        limited
            .write_new("allowed/not-allowed", &mut io::empty())
            .unwrap_err()
            .kind(),
        ErrorKind::PermissionDenied
    );
    // MinIO can filter account-level results to the accessible bucket.
    match BucketBrowser::new(config.clone(), auth)?.list(None) {
        Ok(page) => assert!(page.entries.iter().all(|b| b.name == config.bucket)),
        Err(e) => assert_eq!(e.kind(), ErrorKind::PermissionDenied),
    }
    Ok(())
}

#[test]
#[ignore = "run testing/docker/Test-MinIO.ps1"]
fn unversioned_empty_and_multipart_server_copy() -> io::Result<()> {
    let (mut cfg, auth, _) = setup();
    cfg.bucket.push_str("-plain");
    let client = Client::new(cfg, auth)?;
    const PART: u64 = 64 * 1024 * 1024;
    for (name, size) in [("empty", 0), ("short", 17), ("multi", PART + 53)] {
        // Distinct ranges catch copied chunks starting at the wrong offset.
        let body = io::repeat(0x5a).take(size.min(PART));
        let mut data = body.chain(io::repeat(0x17).take(size.saturating_sub(PART)));
        let original = client.write_new(name, &mut data)?;
        assert!(original.version_id.is_none());
        let dest = format!("copy-{name}");
        let copied = client.copy_new(&original, &dest)?;
        assert_eq!(copied.size, size);
        assert!(client.copy_new(&original, &dest).is_err());
        let mut reader = client.open(&dest)?;
        let mut buffer = [0; 65536];
        let mut pos = 0;
        loop {
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            let split = PART.saturating_sub(pos).min(n as u64) as usize;
            assert!(buffer[..split].iter().all(|&b| b == 0x5a));
            assert!(buffer[split..n].iter().all(|&b| b == 0x17));
            pos += n as u64;
        }
        assert_eq!(pos, size);
        client.delete_revision(&copied)?;
        client.delete_revision(&original)?;
        assert!(client.head(name)?.is_none() && client.head(&dest)?.is_none());
    }
    Ok(())
}

#[test]
#[ignore = "run testing/docker/Test-MinIO.ps1"]
fn signed_bucket_listing_and_private_access() -> io::Result<()> {
    let (config, auth, _) = setup();
    let page = BucketBrowser::new(config.clone(), auth)?.list(None)?;
    assert!(page.entries.iter().any(|b| b.name == config.bucket));
    let guest = Client::new(config.clone(), Credentials::anonymous())?;
    assert_eq!(
        guest.list("", false, None).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    let wrong = Client::new(config, Credentials::new("test", "incorrect", None)?)?;
    assert_eq!(
        wrong.list("", false, None).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    Ok(())
}

#[test]
#[ignore = "run testing/docker/Test-MinIO.ps1"]
fn exact_names_marker_range_and_changed_revision() -> io::Result<()> {
    let (config, _, client) = setup();
    let profile = S3Profile {
        endpoint: config.endpoint,
        bucket: config.bucket,
        path_style: true,
        prefix: "корень #1/".into(),
        ..Default::default()
    };
    // Both account browsing and mounting borrow the same provider-owned credentials.
    let credentials = itinavis_s3_client::Credentials::from_env()?;
    let browser = profile.bucket_browser(Some(credentials.clone()))?;
    let root = profile.connect_with(credentials)?;
    let buckets = browser.list(None)?;
    assert!(buckets.entries.iter().any(|b| b.name == profile.bucket));
    let source = &root.source;
    let folder = source.child(&root.path, "данные + 100%".as_ref())?;
    source.create_dir(&folder)?;
    let key = "корень #1/данные + 100%/№ 1+2 & %2F.bin";
    let path = source.child(&folder, "№ 1+2 & %2F.bin".as_ref())?;
    source.write_new(&path, &mut &b"abcdefghij"[..])?;
    assert_eq!(source.list(&root.path)?.len(), 1);
    let list = source.list(&folder)?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].path, path);
    assert_eq!(read(source.preview(&path, 3)?)?, b"abc");
    assert_eq!(read(client.range(key, 8, 10)?)?, b"ij");
    let id = source.transfer_id(&path)?.unwrap();
    source.publish(&path, Some(id), &mut &b"revision 2"[..])?;
    assert!(
        source
            .publish(&path, Some(id), &mut &b"obsolete"[..])
            .is_err()
    );
    assert!(source.remove_checked(&path, Kind::File, Some(id)).is_err());
    assert_eq!(read(client.open(key)?)?, b"revision 2");
    let versions = root.version_store()?;
    let history = versions.history(&path, None)?;
    let first = history.entries.iter().find(|r| !r.current).unwrap();
    assert_eq!(
        read(versions.read_revision(&path, first, Some(3))?)?,
        b"abc"
    );
    assert!(versions.tags(&path, first)?.is_empty());
    versions.properties(&path, first)?;
    let current = source.transfer_id(&path)?;
    source.remove_checked(&path, Kind::File, current)?;
    let marker = source.transfer_id(&folder)?;
    source.remove_checked(&folder, Kind::Folder, marker)?;
    // MinIO can emit a CommonPrefix for an otherwise empty directory
    // containing only historical versions and delete markers.
    assert!(client.head("корень #1/данные + 100%/")?.is_none());
    assert!(client.list("корень #1/", true, None)?.objects.is_empty());
    assert!(source.list(&folder)?.is_empty());
    Ok(())
}

#[test]
#[ignore = "run testing/docker/Test-MinIO.ps1"]
fn stale_mutations_do_not_remove_a_newer_writer() -> io::Result<()> {
    let (_, _, client) = setup();
    let key = "stale.txt";
    let first = client.write_new(key, &mut &b"first"[..])?;
    assert!(client.write_new(key, &mut &b"collision"[..]).is_err());
    let latest = client.replace(key, &first.etag, &mut &b"latest"[..])?;
    assert!(
        client
            .replace(key, &first.etag, &mut &b"lost update"[..])
            .is_err()
    );
    assert!(client.delete(key, &first.etag).is_err());
    assert_eq!(client.head(key)?.unwrap().version_id, latest.version_id);
    Ok(())
}

#[test]
#[ignore = "run testing/docker/Test-MinIO.ps1"]
fn multipart_and_failed_reader_never_publish_partial_bytes() -> io::Result<()> {
    let (_, _, client) = setup();
    let key = "multipart/test.bin";
    let bytes: Vec<_> = (0..(9 * 1024 * 1024 + 53))
        .map(|n| (n % 251) as u8)
        .collect();
    let uploaded = client.write_new(key, &mut bytes.as_slice())?;
    assert_eq!(uploaded.size, bytes.len() as u64);
    assert!(uploaded.etag.ends_with("-2\""));
    assert_eq!(read(client.open(key)?)?, bytes);
    assert!(client.write_new(key, &mut bytes.as_slice()).is_err());
    assert_eq!(client.head(key)?.unwrap().version_id, uploaded.version_id);
    struct Fault;
    impl Read for Fault {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("simulated source failure"))
        }
    }
    let mut failed = bytes.as_slice().chain(Fault);
    assert!(client.write_new("interrupted.bin", &mut failed).is_err());
    assert!(client.head("interrupted.bin")?.is_none());
    Ok(())
}

#[test]
#[ignore = "run testing/docker/Test-MinIO.ps1"]
fn versions_tags_restore_and_delete_marker() -> io::Result<()> {
    let (_, _, client) = setup();
    let key = "versions/fichier #1 + 50%.txt";
    let first = client.write_new(key, &mut &b"original"[..])?;
    let second = client.replace(key, &first.etag, &mut &b"changed"[..])?;
    assert!(first.version_id.is_some() && first.version_id != second.version_id);
    let versions = client.versions(key, None)?;
    assert_eq!(versions.entries.len(), 2);
    assert!(
        versions
            .entries
            .iter()
            .any(|v| v.latest && v.object.version_id == second.version_id)
    );
    assert_eq!(read(client.open_version(&first, Some(3))?)?, b"ori");
    assert!(client.version_tags(&first)?.is_empty());
    client.version_properties(&first)?;
    let restored = client.restore_version(&first, &second)?;
    assert_eq!(read(client.open(key)?)?, b"original");
    assert_eq!(read(client.open_version(&second, None)?)?, b"changed");
    assert!(client.restore_version(&first, &second).is_err());
    client.delete(key, &restored.etag)?;
    assert!(client.head(key)?.is_none());
    let history = client.versions(key, None)?;
    assert_eq!(history.entries.len(), 4);
    assert!(history.entries.iter().any(|v| v.deleted && v.latest));
    Ok(())
}

#[test]
#[ignore = "run testing/docker/Test-MinIO.ps1"]
fn server_copy_keeps_content_metadata_and_tags() -> io::Result<()> {
    let (_, _, client) = setup();
    let source = client.head("tagged/source.txt")?.unwrap();
    let copied = client.copy_new(&source, "tagged/copied.txt")?;
    assert_eq!(read(client.open(&copied.key)?)?, b"metadata");
    let tags = client.version_tags(&copied)?;
    assert_eq!(tags, vec![("project".to_owned(), "itinavis".to_owned())]);
    let metadata = client.version_properties(&copied)?;
    assert!(
        metadata
            .iter()
            .any(|(k, v)| k == "x-amz-meta-note" && v == "example"),
        "{metadata:?}"
    );
    Ok(())
}

#[test]
#[ignore = "run testing/docker/Test-MinIO.ps1"]
fn server_side_copy_preserves_existing_destination() -> io::Result<()> {
    let (_, _, client) = setup();
    let item = client.write_new("copy/a + b.txt", &mut &b"abc"[..])?;
    let dest = "copy/target.txt";
    let copy = client.copy_new(&item, dest)?;
    assert_eq!(read(client.open(dest)?)?, b"abc");
    let other = client.replace(dest, &copy.etag, &mut &b"external change"[..])?;
    let collision = client.copy_new(&item, dest);
    assert_eq!(read(client.open(dest)?)?, b"external change");
    assert_eq!(client.head(dest)?.unwrap().version_id, other.version_id);
    assert!(collision.is_err());
    Ok(())
}

#[test]
#[ignore = "run testing/docker/Test-MinIO.ps1"]
fn pages_are_complete_and_do_not_leak_sibling_prefixes() -> io::Result<()> {
    let (_, _, client) = setup();
    let prefix = "pages/";
    std::thread::scope(|scope| {
        let writers: Vec<_> = (0..6)
            .map(|shard| {
                let client = &client;
                scope.spawn(move || -> io::Result<()> {
                    for i in (shard..1003).step_by(6) {
                        client.write_new(&format!("{prefix}{i:04}"), &mut io::empty())?;
                    }
                    Ok(())
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap()?
        }
        Ok::<_, io::Error>(())
    })?;
    let first = client.list(prefix, false, None)?;
    assert_eq!(first.objects.len(), 1000);
    let second = client.list(prefix, false, Some(first.next.as_deref().unwrap()))?;
    assert_eq!(second.objects.len(), 3);
    assert!(second.next.is_none());
    let keys = first
        .objects
        .into_iter()
        .chain(second.objects)
        .map(|o| o.key);
    assert!(keys.eq((0..1003).map(|i| format!("{prefix}{i:04}"))));
    Ok(())
}
