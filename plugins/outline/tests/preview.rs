use itinavis_viewer::{Format, ViewerPlugin};
use itinavis_viewer_sdk::{BLOCKS_VERSION, LIMIT, SYNTAX_VERSION, VERSION};
use std::path::Path;

#[test]
fn association_runs_an_outline_on_a_bounded_stream_and_can_be_disabled() {
    let file = Path::new("remote/Notes.MD");
    let program = env!("CARGO_BIN_EXE_itinavis-outline");
    let config = format!("md,markdown={VERSION}|{program}");
    let plugin = ViewerPlugin::resolve(file, &config).unwrap().unwrap();
    assert!(plugin.is_preview());
    let mut doc = "# Глава\nТекст\n## Детали\n".as_bytes().to_vec();
    let result = plugin.preview(doc.as_slice()).unwrap();
    assert_eq!(result.format, Format::Custom("Markdown outline".into()));
    assert_eq!(result.body.trim_end(), "1. Глава\n  3. Детали");
    assert!(!result.truncated);

    doc.resize(LIMIT, b'x');
    doc.extend_from_slice(b"\n# Outside\n");
    let mut stream = doc.as_slice();
    let partial = plugin.preview(&mut stream).unwrap();
    assert!(partial.truncated);
    assert_eq!(partial.body, result.body);
    assert_eq!(stream, b"# Outside\n");
    assert!(
        ViewerPlugin::resolve(file, &format!("# {config}"))
            .unwrap()
            .is_none()
    );
    // Both protocols are valid for the host. This helper implements v1 only.
    for version in [BLOCKS_VERSION, SYNTAX_VERSION] {
        let newer = ViewerPlugin::resolve(file, &format!("md={version}|{program}"))
            .unwrap()
            .unwrap();
        assert!(newer.preview(doc.as_slice()).is_err());
    }
    assert!(ViewerPlugin::resolve(file, &format!("md=itinavis-viewer-v4|{program}")).is_err());
}
