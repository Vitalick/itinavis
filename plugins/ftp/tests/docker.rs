//! Launched by testing/docker/Test-FTP.ps1 with disposable loopback endpoints.
use itinavis_files::{Kind, Publication};
use std::{
    env,
    io::{self, Read},
    path::Path,
};

fn exercise(scheme: &str, port_variable: &str) -> io::Result<()> {
    let port: u16 = env::var(port_variable)
        .expect("run Test-FTP.ps1")
        .parse()
        .unwrap();
    let url = format!("{scheme}://127.0.0.1:{port}/archive");
    let root = itinavis_ftp::connect(&url, "", "", true)?;
    assert_eq!(root.source.publication(), Publication::ReadOnly);
    let listing = root.source.list_tree(&root.path)?;
    let [file] = listing.as_slice() else {
        panic!("Expected one file in the test directory");
    };
    assert_eq!(file.path, Path::new("/probe file.bin"));
    assert_eq!(file.kind, Kind::File);
    assert_eq!(file.size, Some(4096));
    let expected: Vec<u8> = (0..=255).cycle().take(4096).collect();
    let mut body = Vec::new();
    root.source.open(&file.path)?.read_to_end(&mut body)?;
    assert_eq!(body, expected);
    let file_url = root.source.display_path(&file.path);
    assert_eq!(file_url, format!("{url}/probe%20file.bin"));
    let mut suffix = Vec::new();
    itinavis_ftp::open_at(&file_url, "", "", "", 513)?.read_to_end(&mut suffix)?;
    assert_eq!(suffix, &expected[513..]);
    Ok(())
}

#[test]
#[ignore = "requires testing/docker/Test-FTP.ps1"]
fn ftp() -> io::Result<()> {
    exercise("ftp", "ITINAVIS_TEST_FTP")
}

#[test]
#[ignore = "requires testing/docker/Test-FTP.ps1"]
fn explicit_tls() -> io::Result<()> {
    exercise("ftps", "ITINAVIS_TEST_FTP")
}

#[test]
#[ignore = "requires testing/docker/Test-FTP.ps1"]
fn implicit_tls() -> io::Result<()> {
    exercise("ftpsi", "ITINAVIS_TEST_FTPSI")
}
