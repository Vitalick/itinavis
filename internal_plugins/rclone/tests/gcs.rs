//! Run via testing/docker/Test-GCS.ps1. This test is anonymous and local only.
mod common;

#[test]
#[ignore = "requires fake-gcs-server and a dedicated rclone configuration"]
fn gcs_through_public_mount() -> std::io::Result<()> {
    let port = std::env::var("ITINAVIS_TEST_GCS_PORT")
        .expect("use testing/docker/Test-GCS.ps1")
        .parse::<u16>()
        .unwrap();
    let expected = format!(
        "[gcs_probe]\ntype = google cloud storage\nanonymous = true\nenv_auth = false\nno_check_bucket = true\nendpoint = http://127.0.0.1:{port}/storage/v1/\n"
    );
    for name in ["HTTP_PROXY", "HTTPS_PROXY"] {
        assert_eq!(std::env::var(name).as_deref(), Ok("http://127.0.0.1:0"));
    }
    assert_eq!(std::env::var("NO_PROXY").as_deref(), Ok("127.0.0.1"));
    common::check_mount("gcs_probe", "google cloud storage", &expected)
}
