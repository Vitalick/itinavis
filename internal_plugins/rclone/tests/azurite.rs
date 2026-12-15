//! Run via testing/docker/Test-Azurite.ps1. The launcher creates an isolated
//! rclone configuration, uploads disposable fixtures and checks server logs.
mod common;

#[test]
#[ignore = "requires Azurite and rclone in an isolated test process"]
fn azure_blob_through_public_mount() -> std::io::Result<()> {
    let port = std::env::var("ITINAVIS_TEST_AZURITE_PORT")
        .expect("use testing/docker/Test-Azurite.ps1")
        .parse::<u16>()
        .unwrap();
    let expected = format!(
        "[azurite_probe]\ntype = azureblob\naccount = itinavisdev\nendpoint = http://127.0.0.1:{port}/itinavisdev\n"
    );
    common::check_mount("azurite_probe", "azureblob", &expected)
}
