//! Run with testing/docker/Test-WebDAV.ps1. Loopback only, with disposable
//! document roots and credentials generated inside the container.

use itinavis_files::{FileSource, Kind, Publication};
use itinavis_webdav::{connect, methods, resource};
use std::io::{self, ErrorKind, Read};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn bytes(mut stream: impl Read) -> io::Result<Vec<u8>> {
    let mut result = Vec::new();
    stream.read_to_end(&mut result)?;
    Ok(result)
}

// Apache may emit a weak validator in the second a resource is created.
// The driver must never use such an ETag to authorize a write.
fn revision(source: &dyn FileSource, path: &Path) -> io::Result<Option<u128>> {
    let start = Instant::now();
    loop {
        if let Some(id) = source.transfer_id(path)? {
            return Ok(Some(id));
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "missing strong ETag"
        );
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[test]
#[ignore = "requires an isolated Apache mod_dav_fs container"]
fn apache_webdav_and_http() -> io::Result<()> {
    let port = test_port("ITINAVIS_TEST_DAV_PORT");
    exercise(&format!("http://127.0.0.1:{port}/"), "", "")
}

fn test_port(name: &str) -> u16 {
    std::env::var(name)
        .expect("use testing/docker/Test-WebDAV.ps1")
        .parse()
        .unwrap()
}

fn https_url() -> String {
    let port = test_port("ITINAVIS_TEST_DAV_TLS_PORT");
    format!("https://127.0.0.1:{port}/")
}

#[test]
#[ignore = "requires an isolated Apache TLS container without its disposable CA"]
fn apache_rejects_untrusted_tls() {
    assert_eq!(
        methods(&https_url(), "", "").unwrap_err().kind(),
        ErrorKind::NotConnected
    );
}

#[test]
#[ignore = "requires an isolated Apache TLS container with its disposable CA"]
fn apache_webdav_and_https_basic_auth() -> io::Result<()> {
    let url = https_url();
    let password = std::env::var("ITINAVIS_TEST_DAV_PASSWORD").expect("use Test-WebDAV.ps1");
    assert!(!password.is_empty());
    for (user, secret) in [("", ""), ("dav-test", "wrong-password")] {
        let mount = connect(&url, user, secret, false)?;
        assert_eq!(
            mount.source.list(&mount.path).unwrap_err().kind(),
            ErrorKind::PermissionDenied
        );
        assert_eq!(
            mount
                .source
                .create_dir(&mount.path.join("forbidden"))
                .unwrap_err()
                .kind(),
            ErrorKind::PermissionDenied
        );
    }
    let valid = connect(&url, "dav-test", &password, false)?;
    assert!(valid.source.list(&valid.path)?.is_empty());
    exercise(&url, "dav-test", &password)
}

fn exercise(url: &str, user: &str, password: &str) -> io::Result<()> {
    let advertised = methods(url, user, password)?;
    assert!(advertised.iter().any(|m| m == "PROPFIND"));
    let root = connect(url, user, password, false)?;
    let dir = format!(
        "itinavis-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let folder = root.path.join(&dir);
    root.source.create_dir(&folder)?;
    assert!(root.source.create_dir(&folder).is_err());
    let meta = root.source.transfer_info(&folder)?.unwrap();
    assert_eq!(meta.kind, Kind::Folder);
    assert!(
        root.source
            .list(&root.path)?
            .iter()
            .any(|e| e.path == folder)
    );

    let mount = connect(&format!("{url}{dir}/"), user, password, false)?;
    let source = &mount.source;
    let file = mount.path.join("отчёт & #100%.bin");
    let copy = mount.path.join("second.bin");
    let moved = mount.path.join("перенос.bin");
    let content: Vec<u8> = (0..=255).cycle().take(129_557).collect();
    source.write_new(&file, &mut content.as_slice())?;
    let entries = source.list(&mount.path)?;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, file);
    assert_eq!(entries[0].size, Some(content.len() as u64));
    let id = revision(source.as_ref(), &file)?;
    assert_eq!(bytes(source.open_checked(&file, id)?)?, content);
    assert_eq!(bytes(source.preview(&file, 137)?)?, content[..137]);

    let uri = source.display_path(&file);
    assert_eq!(source.resolve_uri(&uri).as_deref(), Some(file.as_path()));
    let http = resource(&uri, user, password)?;
    let remote = &http.source;
    assert_eq!(remote.publication(), Publication::ReadOnly);
    let meta = remote.transfer_info(&http.path)?.unwrap();
    assert_eq!(meta.size, Some(content.len() as u64));
    assert_eq!(bytes(remote.preview(&http.path, 1025)?)?, content[..1025]);
    assert_eq!(bytes(remote.open(&http.path)?)?, content);
    assert_eq!(
        remote
            .write_new(&http.path, &mut io::empty())
            .unwrap_err()
            .kind(),
        ErrorKind::PermissionDenied
    );

    // A server returning a failure after overwriting the target is unsafe.
    // Always verify actual content at both names after the conflict.
    assert_eq!(
        source
            .write_new(&file, &mut &b"conflict"[..])
            .unwrap_err()
            .kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(bytes(source.open(&file)?)?, content);
    assert!(source.copy_new_checked(&file, &copy, id)?);
    assert_eq!(bytes(source.open(&copy)?)?, content);
    source.publish(&file, id, &mut &b"replacement"[..])?;
    assert_eq!(
        source
            .publish(&file, id, &mut &b"stale"[..])
            .unwrap_err()
            .kind(),
        ErrorKind::AlreadyExists
    );
    assert!(source.open_checked(&file, id).is_err());
    assert!(source.remove_checked(&file, Kind::File, id).is_err());
    let current = revision(source.as_ref(), &file)?;
    revision(source.as_ref(), &copy)?;
    assert_ne!(id, current);
    assert_eq!(
        source
            .copy_new_checked(&file, &copy, current)
            .unwrap_err()
            .kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(
        source.rename_new(&copy, &file).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(bytes(source.open(&copy)?)?, content);
    assert_eq!(bytes(source.open(&file)?)?, b"replacement");
    source.rename_new(&copy, &moved)?;
    assert!(source.transfer_info(&copy)?.is_none());
    assert_eq!(bytes(source.open(&moved)?)?, content);
    assert_eq!(
        root.source
            .remove_checked(&folder, Kind::Folder, None)
            .unwrap_err()
            .kind(),
        ErrorKind::Unsupported
    );
    source.remove_checked(&moved, Kind::File, revision(source.as_ref(), &moved)?)?;
    source.remove_checked(&file, Kind::File, current)?;
    assert!(source.list(&mount.path)?.is_empty());
    assert!(remote.transfer_info(&http.path)?.is_none());
    Ok(())
}
